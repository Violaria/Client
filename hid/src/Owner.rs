use ArmillaryHid::{
    Accessory::{Session, Usb::Handle},
    Ch9329::Port::Endpoint,
    Output,
};

use std::{
    io::{self, BufRead, Read, Write},
    sync::mpsc,
};

use ArmillaryHid::{Maximum, Reset, Service::Serve, Target};
// The original private USB request remains valid for existing nodes.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum Destination {
    Usb(Target),
    Serial(Endpoint),
}
fn ReadLine() -> io::Result<Vec<u8>> {
    let mut Data = Vec::new();
    io::stdin()
        .lock()
        .take(Maximum)
        .read_until(b'\n', &mut Data)?;
    if Data.last() != Some(&b'\n') {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(Data)
}
fn Ack() -> io::Result<()> {
    let mut Out = io::stdout().lock();
    Out.write_all(b"OK\n")?;
    Out.flush()
}
pub fn Run() -> io::Result<()> {
    let Args: Vec<_> = std::env::args().skip(1).collect();
    match Args.as_slice() {
        [Arg] if Arg == "--cleanup" => return crate::Supervision::Cleanup(),
        [Arg, Ms] if Arg == "--supervise" => return crate::Supervision::Launch(Ms),
        _ => {}
    }
    let (Tx, Rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        while let Ok(Data) = ReadLine() {
            if Tx.send(Data).is_err() {
                break;
            }
        }
    });
    let Next = || Rx.recv_timeout(Reset).map_err(|_| io::ErrorKind::TimedOut);
    let Target: Destination = serde_json::from_slice(&Next()?)?;
    let (Limit, Managed) = match Args.as_slice() {
        [Arg, Ms] if Arg == "--managed" => (ArmillaryHid::Watchdog(Ms)?, true),
        [] => (Reset, false),
        [Arg] if Arg == "--probe" || Arg == "--recover" => (Reset, false),
        [Arg, Ms] if Arg == "--reset-ms" => (ArmillaryHid::Watchdog(Ms)?, false),
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    };
    let Probe = Args.first().is_some_and(|Arg| Arg == "--probe");
    let Recover = Args.first().is_some_and(|Arg| Arg == "--recover");
    let Guard = || {
        Managed
            .then(|| crate::Supervision::Guard::Start(&Target))
            .transpose()
    };
    let (mut Device, Guard): (Box<dyn Output>, _) = match &Target {
        Destination::Usb(Receiver) => {
            let mut Link = Handle::Open(Receiver.Bus, Receiver.Address, &Receiver.Serial)?;
            if Probe {
                return Ack();
            }
            let Guard = Guard()?;
            ArmillaryHid::Accessory::Recover(&mut Link)?;
            if Recover {
                return Ack();
            }
            let mut Device = Session::Start(Link)?;
            Device.Neutral()?;
            (Box::new(Device), Guard)
        }
        Destination::Serial(Endpoint) => {
            let mut Link = Endpoint.Open()?;
            if Probe || Recover {
                Link.Verify(Endpoint.Baud)?;
                if Recover {
                    Link.ReleaseAll()?;
                }
                return Ack();
            }
            let (Device, Guard) = Link.Start(Endpoint.Baud, Guard)?;
            (Box::new(Device), Guard)
        }
    };
    let Result = Serve(Device.as_mut(), Rx, Limit, Ack);
    Device.Close()?;
    // Only an explicit, acknowledged Close disarms ExecStopPost. A timeout
    // or a broken control pipe still requires recovery after local release.
    if Result.is_ok()
        && let Some(Guard) = Guard
    {
        Guard.Finish()?;
    }
    Result
}

#[cfg(test)]
mod Tests {
    use super::*;
    use ArmillaryHid::{Accessory::Transport, Request};
    use std::{
        cell::RefCell,
        rc::Rc,
        time::{Duration, Instant},
    };
    struct Wire(Rc<RefCell<Vec<Vec<u8>>>>);
    impl Transport for Wire {
        fn Write(&mut self, _: u8, _: u16, _: u16, Payload: &[u8]) -> io::Result<()> {
            self.0.borrow_mut().push(Payload.to_vec());
            Ok(())
        }
    }
    #[test]
    fn LostHeartbeatAndDisconnectBothReleaseBeforeClosing() {
        for Lost in [true, false] {
            let Records = Rc::new(RefCell::new(Vec::new()));
            let mut Here = Session::Start(Wire(Records.clone())).unwrap();
            Records.borrow_mut().clear();
            Here.Neutral().unwrap();
            let (Tx, Rx) = mpsc::channel();
            Tx.send(
                serde_json::to_vec(&Request::Send(ArmillaryHid::Keys::Chord("A").unwrap()))
                    .unwrap(),
            )
            .unwrap();
            if Lost {
                drop(Tx)
            }
            let Limit = Duration::from_millis(30);
            let Start = Instant::now();
            let Error = Serve(&mut Here, Rx, Limit, || Ok(())).unwrap_err();
            drop(Here);
            if Lost {
                assert_eq!(Error.kind(), io::ErrorKind::UnexpectedEof)
            } else {
                assert_eq!(Error.kind(), io::ErrorKind::TimedOut);
                assert!(Start.elapsed() >= Limit)
            }
            let Data = Records.borrow();
            assert_eq!(Data[0], vec![0; 8]);
            let Data = &Data[4..];
            assert!(Data[0].iter().any(|B| *B != 0));
            assert_eq!(Data[1], vec![0; 8]);
            assert_eq!(Data[2..], vec![Vec::<u8>::new(); 4]);
        }
    }
}
