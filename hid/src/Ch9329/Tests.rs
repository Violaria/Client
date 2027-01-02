use super::*;

#[cfg(target_os = "linux")]
#[test]
#[ignore = "explicitly select a connected serial HID by its local stable ID"]
fn ReadOnlyProbe() {
    let Name = std::env::var("ARMILLARY_TEST_SERIAL").unwrap();
    let Link = std::path::Path::new("/dev/serial/by-id").join(Name);
    let mut Endpoint = Port::Bridge::At(&Link).unwrap().Port;
    Endpoint.Baud = std::env::var("ARMILLARY_TEST_BAUD")
        .unwrap()
        .parse()
        .unwrap();
    let mut Module = Endpoint.Open().unwrap();
    assert!(Endpoint.Open().is_err());
    Module.Verify(Endpoint.Baud).unwrap();
    for Kind in [
        Descriptor::Manufacturer,
        Descriptor::Product,
        Descriptor::Serial,
    ] {
        Module.Description(Kind).unwrap();
    }
    let mut Times = Vec::new();
    for _ in 0..32 {
        let Start = std::time::Instant::now();
        let Info = Module.Inspect().unwrap();
        assert!(Info.Connected);
        Times.push(Start.elapsed());
    }
    Times.sort();
    writeln!(
        std::io::stderr(),
        "state query, {:?} median",
        (Times[15] + Times[16]) / 2
    )
    .unwrap();
    drop(Module);
    Endpoint.Open().unwrap().Verify(Endpoint.Baud).unwrap();
}

use std::{cell::RefCell, collections::VecDeque, rc::Rc};
#[derive(Default)]
struct Emulator {
    Requests: Vec<Vec<u8>>,
    Faults: VecDeque<Vec<u8>>,
    Input: VecDeque<u8>,
    Offline: bool,
    Written: Option<Vec<u8>>,
    Version: u8,
}
#[derive(Clone, Default)]
struct Wire(Rc<RefCell<Emulator>>);
fn Response(Command: u8, Bytes: &[u8]) -> Vec<u8> {
    let mut Frame = vec![0x57, 0xab, 0, Command, Bytes.len() as u8];
    Frame.extend(Bytes);
    Frame.push(Frame.iter().map(|Byte| usize::from(*Byte)).sum::<usize>() as u8);
    Frame
}
impl Read for Wire {
    fn read(&mut self, Bytes: &mut [u8]) -> Result<usize> {
        let First = self
            .0
            .borrow_mut()
            .Input
            .pop_front()
            .ok_or(ErrorKind::TimedOut)?;
        Bytes[0] = First;
        Ok(1)
    }
}
impl Write for Wire {
    fn write(&mut self, Data: &[u8]) -> Result<usize> {
        assert_eq!(Data.len(), 6 + usize::from(Data[4]));
        assert_eq!(Data[..3], [0x57, 0xab, 0]);
        assert_eq!(
            Data[..Data.len() - 1]
                .iter()
                .map(|Byte| usize::from(*Byte))
                .sum::<usize>() as u8,
            Data[Data.len() - 1]
        );
        let mut State = self.0.borrow_mut();
        State.Requests.push(Data.to_vec());
        let Reply = match State.Faults.pop_front() {
            Some(Frame) => Frame,
            None => match Data[3] {
                1 => Response(
                    0x81,
                    &[State.Version, u8::from(!State.Offline), 5, 0, 0, 0, 0, 0],
                ),
                8 => {
                    let mut Settings = [0; 50];
                    Settings[..7].copy_from_slice(&[128, 128, 0, 0, 0, 37, 128]);
                    Settings[49] = 42;
                    Response(0x88, State.Written.as_deref().unwrap_or(&Settings))
                }
                9 => {
                    State.Written = Some(Data[5..55].to_vec());
                    Response(0x89, &[0])
                }
                10 => Response(0x8a, &[Data[5], 2, b'A', b'B']),
                Code => Response(Code | 0x80, &[0]),
            },
        };
        State.Input.extend(Reply);
        Ok(Data.len())
    }
    fn flush(&mut self) -> Result<()> {
        Ok(())
    }
}
impl Wire {
    fn Module(&self) -> Module<Self> {
        Module::New(self.clone(), 0).unwrap()
    }
    fn Open(&self) -> Owner<Self> {
        self.Module().Start(DefaultBaud, || Ok(())).unwrap().0
    }
}

#[test]
fn ProbeReadsOnlyAndRefusesTheWrongReceiver() {
    let Bus = Wire::default();
    let mut Module = Bus.Module();
    let State = Module.Inspect().unwrap();
    assert!(State.Connected && State.NumLock && State.ScrollLock && !State.CapsLock);
    assert_eq!(Bus.0.borrow().Requests[0], [0x57, 0xab, 0, 1, 0, 3]);
    assert_eq!(
        Module.Verify(FastBaud).unwrap_err().kind(),
        ErrorKind::Unsupported
    );
    Bus.0.borrow_mut().Offline = true;
    assert_eq!(
        Module
            .Start(DefaultBaud, || -> Result<()> {
                panic!("must not arm cleanup for an offline receiver")
            })
            .err()
            .unwrap()
            .kind(),
        ErrorKind::NotConnected
    );
    assert!(
        Bus.0
            .borrow()
            .Requests
            .iter()
            .all(|Frame| matches!(Frame[3], 1 | 8))
    );
    assert!(Module::New(Bus, 0xff).is_err());
}

#[test]
fn DocumentedFramesAndPositionPreservingRelease() {
    let Bus = Wire::default();
    let mut Owner = Bus.Open();
    Owner.Send(Keys::Chord("Shift+a").unwrap()).unwrap();
    Owner.Send(Report::Consumer { Usage: 0xe2 }).unwrap();
    let Point = Contact { X: 320, Y: 533 };
    Owner
        .Send(Report::AbsolutePointer {
            Buttons: 1,
            Position: Point,
            Wheel: -1,
        })
        .unwrap();
    let Relative = Report::Pointer {
        Buttons: 4,
        X: -127,
        Y: 127,
        Wheel: 1,
    };
    assert!(Owner.Send(Relative).is_err());
    Owner.Release().unwrap();
    Owner.Send(Relative).unwrap();
    drop(Owner);
    let State = Bus.0.borrow();
    let Frames = &State.Requests;
    assert_eq!(
        Frames.iter().map(|Frame| Frame[3]).collect::<Vec<_>>(),
        [8, 1, 2, 3, 5, 2, 3, 4, 5, 2, 5, 3, 5, 5]
    );
    assert_eq!(
        Frames[5],
        [0x57, 0xab, 0, 2, 8, 2, 0, 4, 0, 0, 0, 0, 0, 0x12]
    );
    assert_eq!(Frames[6], [0x57, 0xab, 0, 3, 4, 2, 4, 0, 0, 0x0f]);
    assert_eq!(
        Frames[7],
        [0x57, 0xab, 0, 4, 7, 2, 0, 0x40, 1, 0x15, 2, 0, 0x67]
    );
    assert_eq!(&Frames[8][5..10], [1, 1, 0, 0, 0xff]);
    assert_eq!(Frames[9], Frames[2]);
    assert_eq!(Frames[10], Frames[4]);
    assert_eq!(Frames[11], Frames[3]);
    assert_eq!(&Frames[12][5..10], [1, 4, 0x81, 127, 1]);
    assert_eq!(Frames[13], Frames[4]);
}

#[test]
fn RejectOutOfRangeBeforeWriting() {
    let Bus = Wire::default();
    let mut Owner = Bus.Open();
    for Input in [
        Report::AbsolutePointer {
            Buttons: 0,
            Position: Contact { X: 4096, Y: 0 },
            Wheel: 0,
        },
        Report::Pointer {
            Buttons: 0,
            X: 128,
            Y: 0,
            Wheel: 0,
        },
        Report::Pointer {
            Buttons: 0,
            X: -128,
            Y: 0,
            Wheel: 0,
        },
        Report::Pointer {
            Buttons: 8,
            X: 0,
            Y: 0,
            Wheel: 0,
        },
        Report::Pointer {
            Buttons: 0,
            X: 0,
            Y: 0,
            Wheel: -128,
        },
        Report::Consumer { Usage: 1 },
        Report::Keyboard {
            Modifiers: 0,
            Keys: [4, 4, 0, 0, 0, 0],
        },
        Device::Touch.Empty(),
    ] {
        assert!(Owner.Send(Input).is_err());
    }
    assert_eq!(Bus.0.borrow().Requests.len(), 5);
}
#[test]
fn MissingOrCorruptRepliesNeverRepeatAPress() {
    let mut BadSum = Response(0x82, &[0]);
    BadSum[6] ^= 1;
    for Reply in [
        vec![],
        vec![0x57, 0xab],
        vec![0x57, 0xab, 1, 0x82, 1],
        vec![0x57, 0xab, 0, 0x82, 65],
        Response(0x83, &[0]),
        Response(0x82, &[0, 0]),
        BadSum,
    ] {
        let Bus = Wire::default();
        let mut Owner = Bus.Open();
        Bus.0.borrow_mut().Faults.extend([Reply, vec![]]);
        let Key = Keys::Code(65).unwrap();
        assert!(Owner.Send(Key).is_err());
        assert_eq!(Owner.Status().Connection, Connection::Uncertain);
        assert!(Owner.Send(Key).is_err());
        assert!(Owner.Held(Device::Keyboard));
        Owner.Close().unwrap();
        assert_eq!(Owner.Status().Receiver, Receiver::Detached);
        let State = Bus.0.borrow();
        assert_eq!(
            State.Requests[5..]
                .iter()
                .map(|Frame| Frame[3])
                .collect::<Vec<_>>(),
            [2, 2, 3, 5, 2]
        );
        assert!(
            State.Requests[6..]
                .iter()
                .filter(|Frame| Frame[3] == 2)
                .all(|Frame| Frame[5..13] == [0; 8])
        );
    }
}

#[test]
fn BothErrorReplyFormsPreserveAllStatusCodes() {
    for Code in 0xe1..=0xe6 {
        for Command in [0x82, 0xc2] {
            let Bus = Wire::default();
            let mut Owner = Bus.Open();
            Bus.0
                .borrow_mut()
                .Faults
                .push_back(Response(Command, &[Code]));
            let Reason = Owner.Send(Keys::Code(65).unwrap()).unwrap_err();
            assert_eq!(Reason.downcast::<Rejection>().unwrap().0, Code);
            assert!(!Owner.Held(Device::Keyboard));
        }
    }
}

#[test]
fn ConfigurationUsesCorrectByteOrdersAndLeavesReservedBytesIntact() {
    let Bus = Wire::default();
    let mut Module = Bus.Module();
    assert!(Module.Configure(1, None, &[]).is_err());
    assert!(
        Module
            .SetDescription(Descriptor::Serial, &"x".repeat(24))
            .is_err()
    );
    Module
        .Configure(FastBaud, Some((0x1234, 0x5678)), &[Descriptor::Product])
        .unwrap();
    assert_eq!(Module.Identity().unwrap(), (0x1234, 0x5678));
    Module.SetDescription(Descriptor::Product, "AB").unwrap();
    assert_eq!(Module.Description(Descriptor::Product).unwrap(), b"AB");
    Module.Reset().unwrap();
    let State = Bus.0.borrow();
    let Frames = &State.Requests;
    assert_eq!(
        Frames.iter().map(|Frame| Frame[3]).collect::<Vec<_>>(),
        [8, 9, 8, 11, 10, 15]
    );
    let Payload = &Frames[1][5..55];
    assert_eq!(Payload[..7], [0, 0, 0, 0, 1, 0xc2, 0]);
    assert_eq!(Payload[11..15], [0x34, 0x12, 0x78, 0x56]);
    assert_eq!(Payload[36], 0x82);
    assert_eq!(Payload[49], 42);
    assert_eq!(Frames[3][5..9], [1, 2, b'A', b'B']);
}

#[test]
fn SameReleaseContractAsOtherOwners() {
    for (Version, Buttons) in [(0x30, 7), (0x38, 31), (0x39, 7)] {
        let Bus = Wire::default();
        Bus.0.borrow_mut().Version = Version;
        crate::Tests::Conformance(&mut Bus.Open(), Buttons, false);
    }
}

#[test]
fn HeartbeatLossPipeClosureAndReceiverRemovalReleaseTheChord() {
    use std::sync::mpsc;
    for Failure in [
        ErrorKind::TimedOut,
        ErrorKind::UnexpectedEof,
        ErrorKind::NotConnected,
    ] {
        let Bus = Wire::default();
        let mut Owner = Bus.Open();
        let (Sender, Reader) = mpsc::channel();
        let Press = Request::Send(Keys::Chord("Ctrl+a").unwrap());
        Sender.send(serde_json::to_vec(&Press).unwrap()).unwrap();
        match Failure {
            ErrorKind::UnexpectedEof => drop(Sender),
            ErrorKind::NotConnected => {
                Bus.0.borrow_mut().Offline = true;
                Sender
                    .send(serde_json::to_vec(&Request::Heartbeat).unwrap())
                    .unwrap();
            }
            _ => {}
        }
        let Limit = Duration::from_millis(20);
        let Start = std::time::Instant::now();
        let Error = Service::Serve(&mut Owner, Reader, Limit, |_| Ok(())).unwrap_err();
        assert_eq!(Error.kind(), Failure);
        if Failure == ErrorKind::TimedOut {
            assert!(Start.elapsed() >= Limit);
        }
        drop(Owner);
        let State = Bus.0.borrow();
        assert_eq!(State.Requests.last().unwrap(), &State.Requests[2]);
        assert_eq!(State.Requests[5][5..13], [1, 0, 4, 0, 0, 0, 0, 0]);
    }
}

#[test]
fn RecoveryChecksTheLineAndResetsEvenAfterAReleaseFails() {
    let Bus = Wire::default();
    Bus.0.borrow_mut().Offline = true;
    assert!(Bus.Module().Recover(FastBaud).is_err());
    assert_eq!(Bus.0.borrow().Requests.len(), 1);
    let mut Settings = [0; 50];
    Settings[3..7].copy_from_slice(&DefaultBaud.to_be_bytes());
    Bus.0
        .borrow_mut()
        .Faults
        .extend([Response(0x88, &Settings), Response(0xc2, &[0xe6])]);
    assert!(Bus.Module().Recover(DefaultBaud).is_err());
    assert_eq!(
        Bus.0
            .borrow()
            .Requests
            .iter()
            .map(|Frame| Frame[3])
            .collect::<Vec<_>>(),
        [8, 8, 2, 3, 5, 15]
    );
}

#[test]
fn LedNotificationsCannotReplaceTheCommandAcknowledgement() {
    let Bus = Wire::default();
    let mut Owner = Bus.Open();
    let Status = Response(0x81, &[0x38, 1, 2, 0, 0, 0, 0, 0]);
    Bus.0.borrow_mut().Input.extend(Status.clone());
    Owner.Send(Keys::Code(65).unwrap()).unwrap();
    Owner.Release().unwrap();
    assert!(Bus.0.borrow().Input.is_empty());
    Bus.0.borrow_mut().Faults.push_back(Status);
    assert_eq!(
        Owner.Send(Keys::Code(65).unwrap()).unwrap_err().kind(),
        ErrorKind::TimedOut
    );
    assert_eq!(Owner.Status().Connection, Connection::Uncertain);
}
