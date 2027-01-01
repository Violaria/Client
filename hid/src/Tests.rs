use super::*;
use Accessory::{Session, Transport};
use std::{cell::RefCell, rc::Rc};

type Trace = Rc<RefCell<Vec<(u8, u16, u16, Vec<u8>)>>>;
struct Wire(Trace, Option<usize>);
impl Transport for Wire {
    fn Write(&mut self, Request: u8, Id: u16, Offset: u16, Data: &[u8]) -> Result<()> {
        let mut Records = self.0.borrow_mut();
        Records.push((Request, Id, Offset, Data.to_vec()));
        if Some(Records.len()) == self.1 {
            return Err(ErrorKind::TimedOut.into());
        }
        Ok(())
    }
}

#[test]
fn ReportDescriptorsAreCompleteAndChunkedAtEndpointZero() {
    let Trace = Trace::default();
    let mut Owner = Session::Start(Wire(Trace.clone(), None)).unwrap();
    Owner.Close().unwrap();
    let Records = Trace.borrow();
    let mut Items = Records.iter();
    for Id in 0x4160..=0x4163 {
        let (Op, Part, Size, Data) = Items.next().unwrap();
        assert_eq!((*Op, *Part, Data.len()), (54, Id, 0));
        let mut Offset = 0;
        while Offset < *Size {
            let (Op, Part, Next, Data) = Items.next().unwrap();
            assert_eq!((*Op, *Part, *Next), (56, Id, Offset));
            assert!((1..=64).contains(&Data.len()));
            Offset += Data.len() as u16;
        }
        assert_eq!(Offset, *Size);
    }
    assert_eq!(
        Items.map(|R| (R.0, R.1)).collect::<Vec<_>>(),
        [(55, 0x4163), (55, 0x4162), (55, 0x4161), (55, 0x4160)]
    );
}
#[test]
fn FailedRegistrationUnwindsOnlyAcquiredDevices() {
    let Trace = Trace::default();
    assert!(Session::Start(Wire(Trace.clone(), Some(4))).is_err());
    assert_eq!(
        Trace.borrow()[4..]
            .iter()
            .map(|R| (R.0, R.1))
            .collect::<Vec<_>>(),
        [(55, 0x4161), (55, 0x4160)]
    );
}
fn Chord() -> Report {
    Report::Keyboard {
        Modifiers: 1,
        Keys: [6, 0, 0, 0, 0, 0],
    }
}
#[test]
fn FailedAcknowledgementOnlyAllowsCleanup() {
    let Trace = Trace::default();
    let mut Device = Session::Start(Wire(Trace.clone(), Some(10))).unwrap();
    assert!(Device.Send(Chord()).is_err());
    assert!(Device.Held(super::Device::Keyboard));
    assert_eq!(
        Device.Status(),
        Status {
            Connection: Connection::Uncertain,
            Receiver: Receiver::Unknown
        }
    );
    assert!(Device.Send(Chord()).is_err());
    Device.Close().unwrap();
    let Trace = Trace.borrow();
    assert_eq!(Trace[9].3, [1, 0, 6, 0, 0, 0, 0, 0]);
    assert_eq!(Trace[10].3, [0; 8]);
    assert_eq!(Trace[11].0, 55);
}
#[test]
fn DropReleasesOnlyHeldContactsAndButtonsBeforeUnregister() {
    let Trace = Trace::default();
    let mut Owner = Session::Start(Wire(Trace.clone(), None)).unwrap();
    let Point = Contact { X: 257, Y: 32767 };
    Owner
        .Send(Report::Touch {
            Fingers: [Some(Point), Some(Point)],
        })
        .unwrap();
    Owner
        .Send(Report::Pointer {
            Buttons: 16,
            X: -500,
            Y: 0,
            Wheel: -1,
        })
        .unwrap();
    drop(Owner);
    let Trace = Trace.borrow();
    assert_eq!(Trace[9].3, [1, 0, 1, 1, 255, 127, 1, 1, 1, 1, 255, 127, 2]);
    assert_eq!(Trace[10].3, [16, 12, 254, 0, 0, 255]);
    assert_eq!(Trace[11].3, [0; 6]);
    assert_eq!(Trace[12].3, [0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0]);
    assert_eq!(Trace[13].0, 55);
}
#[test]
fn InvalidReportsNeverReachUsb() {
    let Trace = Trace::default();
    let mut Owner = Session::Start(Wire(Trace.clone(), None)).unwrap();
    for Report in [
        Report::Pointer {
            Buttons: 32,
            X: 0,
            Y: 0,
            Wheel: 0,
        },
        Report::Consumer { Usage: 1 },
        Report::Touch {
            Fingers: [Some(Contact { X: 32768, Y: 0 }), None],
        },
    ] {
        assert!(Owner.Send(Report).is_err());
    }
    assert!(!Trace.borrow().iter().any(|R| R.0 == 57));
}
#[test]
fn ReleaseFailureDoesNotSkipRemainingDevices() {
    let Trace = Trace::default();
    let mut Owner = Session::Start(Wire(Trace.clone(), Some(12))).unwrap();
    Owner.Send(Chord()).unwrap();
    Owner.Send(Report::Consumer { Usage: 0x224 }).unwrap();
    assert!(Owner.Close().is_err());
    let Trace = Trace.borrow();
    assert_eq!(Trace[12].3, [0, 0]);
    assert_eq!(Trace.iter().filter(|R| R.0 == 55).count(), 4);
}

// The same checks run against a transport-independent fixture and each USB owner.
#[derive(Default)]
struct State(Presses, bool);
impl Output for State {
    fn Status(&self) -> Status {
        if self.1 {
            Status {
                Connection: Connection::Closed,
                Receiver: Receiver::Detached,
            }
        } else {
            Status {
                Connection: Connection::Ready,
                Receiver: Receiver::Registered,
            }
        }
    }
    fn Pressed(&self, Part: Device) -> Option<Report> {
        self.0.0[Part.Index()]
    }
    fn ReleaseDevice(&mut self, Part: Device) -> Result<()> {
        self.0.0[Part.Index()] = None;
        Ok(())
    }
    fn Close(&mut self) -> Result<()> {
        self.1 = true;
        self.Release()
    }
    fn Send(&mut self, Report: Report) -> Result<()> {
        let (Part, _, Down) = Report.Encode()?;
        if self.1 {
            return Err(ErrorKind::BrokenPipe.into());
        }
        self.0.Record(Part, Report, Down);
        Ok(())
    }
}
pub(crate) fn Conformance(Out: &mut dyn Output, Buttons: u8, Touch: bool) {
    let Contact = Contact { X: 12, Y: 14 };
    let Events = [
        Keys::Chord("Ctrl+A").unwrap(),
        Report::Pointer {
            Buttons,
            X: -4,
            Y: 3,
            Wheel: 2,
        },
        Report::Touch {
            Fingers: [Some(Contact), Some(crate::Contact { X: 80, Y: 42 })],
        },
        Keys::Chord("Back").unwrap(),
    ];
    let Supported = |Part: &Device| *Part != Device::Touch || Touch;
    for (Part, Report) in Device::All.into_iter().zip(Events) {
        if !Supported(&Part) {
            assert_eq!(Out.Send(Report).unwrap_err().kind(), ErrorKind::Unsupported);
            continue;
        }
        assert_eq!(
            Out.Status(),
            Status {
                Connection: Connection::Ready,
                Receiver: Receiver::Registered
            }
        );
        assert!(!Out.Held(Part));
        Out.Send(Report).unwrap();
        assert!(Out.Held(Part));
        assert!(Out.Pressed(Part) == Some(Report));
    }
    Out.ReleaseDevice(Device::Pointer).unwrap();
    assert!(!Out.Held(Device::Pointer));
    assert!(Out.Held(Device::Keyboard));
    Out.Release().unwrap();
    Out.Release().unwrap();
    for Part in Device::All {
        assert!(!Out.Held(Part))
    }
    assert_eq!(
        Out.Send(Report::Pointer {
            Buttons: 64,
            X: 0,
            Y: 0,
            Wheel: 0
        })
        .unwrap_err()
        .kind(),
        ErrorKind::InvalidInput
    );
    for (Part, Event) in Device::All.into_iter().zip(Events) {
        if Supported(&Part) {
            Out.Send(Event).unwrap();
        }
    }
    Out.Close().unwrap();
    Out.Close().unwrap();
    assert_eq!(
        Out.Status(),
        Status {
            Connection: Connection::Closed,
            Receiver: Receiver::Detached
        }
    );
    assert!(Device::All.iter().all(|Part| !Out.Held(*Part)));
    assert_eq!(
        Out.Send(Events[0]).unwrap_err().kind(),
        ErrorKind::BrokenPipe
    );
}
#[test]
fn OwnersMeetTheSameReleaseContract() {
    Conformance(&mut State::default(), 31, true);
    Conformance(
        &mut Session::Start(Wire(Trace::default(), None)).unwrap(),
        31,
        true,
    );
}

#[test]
fn RecoveryUsesReservedIdsAndNeverReplaysAPress() {
    let Calls = Trace::default();
    Accessory::Recover(&mut Wire(Calls.clone(), None)).unwrap();
    let Records = Calls.borrow();
    assert_eq!(Records.len(), 8);
    for (I, Pair) in Records.as_chunks::<2>().0.iter().enumerate() {
        assert_eq!((Pair[0].0, Pair[1].0), (57, 55));
        assert_eq!(
            (Pair[0].1, Pair[1].1),
            (0x4160 + I as u16, 0x4160 + I as u16)
        );
        assert_eq!(
            Pair[0].3.iter().filter(|V| **V != 0).count(),
            usize::from(I == 2)
        );
        if I == 2 {
            assert_eq!(Pair[0].3[7], 1);
        }
    }
    let Calls = Trace::default();
    assert!(Accessory::Recover(&mut Wire(Calls.clone(), Some(2))).is_err());
    assert_eq!(Calls.borrow().len(), 8);
}

#[test]
fn RegistrationDelayCanOnlyRetryNeutralReports() {
    struct Deferred(usize);
    impl Transport for Deferred {
        fn Write(&mut self, Request: u8, _: u16, _: u16, Data: &[u8]) -> Result<()> {
            if Request == 57 {
                self.0 += 1;
                if self.0 == 1 || self.0 == 6 {
                    if self.0 == 1 {
                        assert_eq!(Data, [0; 8]);
                    }
                    return Err(ErrorKind::NotFound.into());
                }
            }
            Ok(())
        }
    }
    let mut Owner = Session::Start(Deferred(0)).unwrap();
    Owner.Neutral().unwrap();
    assert!(Owner.Send(Chord()).is_err());
    assert_eq!(Owner.Status().Connection, Connection::Uncertain);
    assert!(Owner.Neutral().is_err());
    Owner.Close().unwrap();
    assert!(Owner.Neutral().is_err());
    for Value in ["", "0", "99", "0x100", "99999999"] {
        assert!(Watchdog(Value).is_err());
    }
    assert_eq!(Watchdog("1500").unwrap(), Duration::from_millis(1500));
}
