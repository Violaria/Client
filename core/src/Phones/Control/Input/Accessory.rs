//! USB ownership belongs to the local helper. The node keeps the lease,
//! observation, application policy, pending marker and verified receipt.
use super::*;
use crate::Screens::Playback::{self, Event};
use crate::Screens::{
    Capabilities, Discovery,
    Helper::{Owner, Pipe, Receiver, Startup},
    InputBackend, Missing, Offer, Ownership,
};
#[cfg(test)]
use ArmillaryHid::Request;
use ArmillaryHid::{Keys, Report, Target as Receiver};
use ArmillaryProtocol::ScreenComponent;
use tokio::sync::mpsc;
#[cfg(test)]
#[cfg(unix)]
use tokio::time::timeout;

pub(super) struct Factory;
const Settings: [(&str, &str, &[&str]); 4] = [
    ("ReplyTimeoutMs", "140", &["100", "140", "200"]),
    ("CalibrationTimeoutMs", "7000", &["6000", "7000", "8000"]),
    ("SurfaceSettleMs", "550", &["450", "550", "650"]),
    ("ProbeHoldMs", "75", &["65", "75", "90"]),
];
fn ReplyTime(Choice: Option<&ScreenComponent>) -> Duration {
    let (Key, Default, _) = Settings[0];
    let Value = Choice
        .and_then(|C| C.Settings.get(Key))
        .map_or(Default, String::as_str);
    Duration::from_millis(Value.parse().expect("validated reply interval"))
}
type Result<T> = std::result::Result<T, Missing>;

fn Locate(Serial: &str) -> Result<Receiver> {
    let mut Found = None;
    for Device in std::fs::read_dir("/sys/bus/usb/devices").map_err(|_| Missing::Input)? {
        let Path = Device.map_err(|_| Missing::Input)?.path();
        let Read = |Name: &str| std::fs::read_to_string(Path.join(Name)).ok();
        if Read("serial").as_deref().map(str::trim) != Some(Serial) {
            continue;
        }
        if Found.is_some() {
            return Err(Missing::Target);
        }
        let Number = |Name| {
            Read(Name)
                .and_then(|N| N.trim().parse::<u8>().ok())
                .ok_or(Missing::Target)
        };
        Found = Some(Receiver {
            Bus: Number("busnum")?,
            Address: Number("devnum")?,
            Serial: Serial.into(),
        });
    }
    Found.ok_or(Missing::Target)
}

async fn Connect(B: &Binding, Choice: Option<&ScreenComponent>) -> Result<Pipe> {
    let Serial = B.Configuration.Target.clone();
    let Target = tokio::task::spawn_blocking(move || Locate(&Serial))
        .await
        .map_err(|_| Missing::Input)??;
    let Watchdog = match Choice {
        Some(Choice) => Some(match Choice.Settings.get("WatchdogMs") {
            Some(Value) => {
                ArmillaryHid::Watchdog(Value).map_err(|_| Missing::InvalidConfiguration)?
            }
            None => ArmillaryHid::Reset,
        }),
        None => None,
    };
    Pipe::Open(Receiver(Watchdog), &Target, Watchdog, ReplyTime(Choice)).await
}

const ContactLimit: u8 = 2;
const CoordinateLimit: u32 = 32767;
fn Declaration() -> Capabilities {
    Capabilities {
        ResetTimeoutMs: ArmillaryHid::Reset.as_millis() as u32,
        AsciiText: true,
        Layouts: vec!["US".into()],

        Contacts: ContactLimit,
        TouchRange: CoordinateLimit,
        CalibrationPending: true,
        ConsumerKeys: ["Back"].map(String::from).into(),
        ..Capabilities::BridgeGesture()
    }
}
impl Discovery<Binding> for Factory {
    fn Id(&self) -> &'static str {
        "AOA"
    }
    fn Discover<'a>(&'a self, B: &'a Binding) -> BoxFuture<'a, Vec<Offer>> {
        Box::pin(async move {
            if !cfg!(target_os = "linux")
                || B.Configuration.Kind != PhoneKind::Usb
                || !Registry::HasDisplay(B, &[])
            {
                return vec![];
            }
            let Ok(Probe) = Connect(B, None).await else {
                return vec![];
            };
            if Probe.Wait().await.is_err() {
                return vec![];
            }
            let mut Item = Registry::Item(B, "AOA HID", Declaration())
                .WithMotion()
                .WithLoop(Default::default());
            Item.Parameters.push(ArmillaryProtocol::ScreenParameter {
                Name: "WatchdogMs".into(),
                Default: ArmillaryHid::Reset.as_millis().to_string(),
                Choices: ArmillaryHid::Timeouts.map(String::from).into(),
            });
            Item.Parameters
                .extend(Settings.map(|(Name, Default, Choices)| {
                    ArmillaryProtocol::ScreenParameter {
                        Name: Name.into(),
                        Default: Default.into(),
                        Choices: Choices.iter().map(|V| V.to_string()).collect(),
                    }
                }));
            vec![Item]
        })
    }
}

impl InputBackend<Binding> for Factory {
    type Session = Box<dyn Driver>;
    #[cfg(test)]
    fn Fixture(&self) -> (Capabilities, Self::Session) {
        let (Queue, mut Rx) = mpsc::channel::<crate::Screens::Helper::Order>(2);
        if let Ok(Probe) = Conformance::Trace.try_with(Arc::clone) {
            tokio::spawn(async move {
                while let Some((Request, Reply)) = Rx.recv().await {
                    match Request {
                        Request::Send(_) if !Probe.Press() => continue,
                        Request::Release => Probe.Release(),
                        _ => {}
                    }
                    if Reply.send(Ok(())).is_err() {
                        break;
                    }
                }
            });
        }
        (
            Declaration(),
            Box::new(Owner {
                Reply: ReplyTime(None),
                Queue,
            }),
        )
    }
    fn Open<'a>(
        &'a self,
        B: &'a Binding,
        Choice: &'a ScreenComponent,
        Ownership: Ownership,
    ) -> BoxFuture<'a, Result<Self::Session>> {
        Box::pin(async move {
            if Ownership.Cancelled() {
                return Err(Missing::Input);
            }
            let Pipe = Connect(B, Some(Choice)).await?;
            let (Queue, Receiver) = mpsc::channel(2);
            // On every error the receiver is dropped, all waiters fail and
            // closing stdin requests unconditional release from the owner.
            tokio::spawn(async move {
                if Owner::Run(Pipe, &Ownership, Receiver).await.is_err() {
                    Ownership.Unconfirmed();
                }
            });
            Ok(Box::new(Owner {
                Queue,
                Reply: ReplyTime(Some(Choice)),
            }) as Box<dyn Driver>)
        })
    }
}

fn Touch(Points: &[Pixel], Map: impl Fn(Pixel) -> Result<Pixel>) -> Result<Report> {
    if Points.is_empty() || Points.len() > usize::from(ContactLimit) {
        return Err(Missing::Touch);
    }
    let mut Fingers = [None; 2];
    for (Finger, Point) in Fingers.iter_mut().zip(Points) {
        let P = Map(*Point)?;
        if P.X > CoordinateLimit || P.Y > CoordinateLimit {
            return Err(Missing::Touch);
        }
        *Finger = Some(ArmillaryHid::Contact {
            X: P.X as u16,
            Y: P.Y as u16,
        });
    }
    Ok(Report::Touch { Fingers })
}
fn Encode(Event: &Event) -> Result<Report> {
    match Event {
        Event::KeyName(Name) if Name == "Back" => Keys::Chord(Name).map_err(|_| Missing::Keyboard),

        Event::Character(Letter) => Keys::Ascii(&Letter.to_string())
            .map_err(|_| Missing::Keyboard)?
            .pop()
            .ok_or(Missing::Keyboard),
        _ => Err(Missing::Input),
    }
}
impl Driver for Owner {
    fn Calibrate<'a>(&'a self, Surface: Calibration::Surface<'a>) -> BoxFuture<'a, Outcome<()>> {
        Box::pin(async move { Surface.Calibrate(self, |P| Touch(&[P], Ok)).await })
    }
    fn Prepare<'a>(&'a self, Endpoint: Endpoint<'a>, Input: Intent) -> Outcome<Issue<'a>> {
        let Batch = Input.Batch.ok_or_else(Deny)?;
        let mut Query = Input.Command;
        let Pointing = matches!(
            Input.Action,
            Some(
                ScreenAction::Click(_)
                    | ScreenAction::Touch(_)
                    | ScreenAction::LongPress(_)
                    | ScreenAction::Drag(_)
            )
        );
        let Action = Input.Action.as_ref().ok_or_else(Deny)?;
        Query["Expected"] = json!(ArmillaryKernel::Screen::Permission(Action).ok_or_else(Deny)?);
        if let ScreenAction::Key(K) = Action {
            Query["Key"] = json!(K.Name);
        }
        Query["Action"] = json!("CheckExternal");
        let Limit = Batch.Duration() + Startup;
        Endpoint.Guard.Prepare(&mut Query);
        Ok(Box::pin(async move {
            let Reports = if Pointing {
                let Some(Mapping) = Input.Mapping else {
                    return Delivery::Protected;
                };
                let Ok(Map) = Mapping.Map(CoordinateLimit).await else {
                    return Delivery::Protected;
                };
                Batch.Translate(|E| match E {
                    Event::Contacts(Points) => Touch(Points, &Map),
                    _ => Err(Missing::Touch),
                })
            } else {
                Batch.Translate(Encode)
            };
            let Ok(Reports) = Reports else {
                return Delivery::Protected;
            };
            // Before sending, reject stale pages, unsafe focus and protected fields.
            let Check = Endpoint.Invoke(&Query).await;
            if Pointing
                && let Ok(Value) = &Check
                && Value["Colors"].as_str().is_some_and(|S| S.len() == 4096)
            {
                Query["Check"]["Colors"] = Value["Colors"].clone();
                Query["Check"]["Sample"] = Value::Null;
            } else if Pointing || !matches!(&Check,Ok(V) if V=="Ready") {
                // The external device has not received a report yet. A malformed
                // preflight cannot be interpreted as success or an issued input.
                return match Delivery::FromBridge(Check) {
                    Delivery::Unconfirmed | Delivery::Verified => Delivery::Protected,
                    Other => Other,
                };
            }
            let Allowed = || !self.Queue.is_closed();
            if Playback::Play(self, &Reports, Allowed, tokio::time::Instant::now() + Limit)
                .await
                .is_err()
            {
                return Delivery::Unconfirmed;
            }
            // After sending, require a visible effect or exact text readback.
            Query["Action"] = json!("VerifyExternal");
            if matches!(Endpoint.Invoke(&Query).await,Ok(V) if V=="Done") {
                Delivery::Verified
            } else {
                Delivery::Unconfirmed
            }
        }))
    }
}

#[cfg(all(test, unix))]
mod Tests {
    use super::*;
    use std::path::Path;
    use tokio::process::Command;

    async fn Helper(Record: &Path, Fail: bool) -> Pipe {
        let mut Child = Command::new("sh")
            .args([
                "-c",
                r#"while IFS= read -r command; do
                case "$command" in
                    *Heartbeat*) ;;
                    *Close*) printf 'closed\n' >> "$1"; printf 'OK\n'; exit 0 ;;
                    *) printf 'press\n' >> "$1"; if test "$2" = fail; then exit 1; fi ;;
                esac
                printf 'OK\n'
            done"#,
                "test",
            ])
            .arg(Record)
            .arg(if Fail { "fail" } else { "ok" })
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        Pipe {
            Writer: Child.stdin.take().unwrap(),
            Reader: Child.stdout.take().unwrap(),
            Child,
            Watchdog: ArmillaryHid::Reset,
            Reply: ReplyTime(None),
        }
    }
    #[tokio::test]
    async fn TakeoverCancellationAndDisconnectFenceTheOriginalReceiver() {
        for Scenario in ["takeover", "cancel", "disconnect"] {
            let Home = tempfile::tempdir().unwrap();
            let Base = Paths(Home.path(), "lease");
            let Log = Home.path().join("events");
            let Permit = Permit::Acquire(&Base, LeaseTime).unwrap();
            let Guard = Ownership::Retain(&Permit, &Base).unwrap();
            let Pipe = Helper(&Log, Scenario == "disconnect").await;
            let (Queue, Receiver) = mpsc::channel(2);
            let Sender = Owner {
                Queue,
                Reply: Pipe.Reply,
            };
            let Run = tokio::spawn(async move {
                if Owner::Run(Pipe, &Guard, Receiver).await.is_err() {
                    Guard.Unconfirmed();
                }
            });
            let Press = Sender.Send(Request::Send(Keys::Chord("A").unwrap())).await;
            drop(Permit);
            if Scenario == "disconnect" {
                assert_eq!(Press, Err(Missing::Input));
            } else {
                Press.unwrap();
                assert!(Lock(&Base, "lock").is_err());
                if Scenario == "takeover" {
                    Change(&Base, Handoff::Pause).await.unwrap();
                } else {
                    Playback::Output::Abort(&Sender);
                }
            }
            timeout(Duration::from_secs(2), Run).await.unwrap().unwrap();
            assert!(Lock(&Base, "lock").is_ok());
            assert_eq!(Base.with_extension("hold").exists(), Scenario != "cancel");
            let Events = std::fs::read_to_string(&Log).unwrap();
            if Scenario == "disconnect" {
                assert_eq!(Events, "press\n");
            } else {
                assert_eq!(Events, "press\nclosed\n");
            }
            assert_eq!(Sender.Send(Request::Heartbeat).await, Err(Missing::Input));
        }
    }

    #[tokio::test]
    async fn StopWhileHeldClosesTheHelperAndFencesTheUncertainInput() {
        let Home = tempfile::tempdir().unwrap();
        let Base = Paths(Home.path(), "lease");
        let Log = Home.path().join("events");
        let Permit = Permit::Acquire(&Base, LeaseTime).unwrap();
        let Guard = Ownership::Retain(&Permit, &Base).unwrap();
        let Pipe = Helper(&Log, false).await;
        let (Queue, Receiver) = mpsc::channel(2);
        let Sender = Owner {
            Queue,
            Reply: Pipe.Reply,
        };
        let Worker = tokio::spawn(async move { Owner::Run(Pipe, &Guard, Receiver).await });
        let Commands = [
            Playback::Command::Send(Keys::Chord("A").unwrap()),
            Playback::Command::Delay(Duration::from_secs(15)),
            Playback::Command::Release,
        ];
        let Connection = Slot::default();
        let Ledger = Ledger::Open(Home.path()).unwrap();
        let Call = ToolCall {
            Id: "press".into(),
            Name: "Phone".into(),
            Arguments: json!({}),
        };
        let Issue = Box::pin(async {
            Playback::Play(
                &Sender,
                &Commands,
                || true,
                tokio::time::Instant::now() + Duration::from_secs(20),
            )
            .await
            .unwrap();
            Delivery::Verified
        });
        let Dispatch = IssueOnce(
            &Base,
            &Ledger,
            &Call,
            || Ok(()),
            Box::pin(Connection.RunAction(Issue)),
        );
        let Operator = async {
            while !Log.exists() {
                tokio::task::yield_now().await;
            }
            Connection
                .StopAction(&Connection.ActionVersion().unwrap())
                .unwrap();
        };
        let (Result, ()) = timeout(Duration::from_secs(3), async {
            tokio::join!(Dispatch, Operator)
        })
        .await
        .unwrap();
        assert_eq!(Result.err().unwrap().Unknown, Some(true));
        drop(Permit);
        timeout(Duration::from_secs(2), Worker)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(std::fs::read_to_string(Log).unwrap(), "press\nclosed\n");
        assert!(Lock(&Base, "lock").is_ok());
        assert!(!Base.with_extension("hold").exists());
        assert!(Base.with_extension("pending").exists());
        assert_eq!(Ledger.Recall(&Call.Id).Fault.unwrap().Unknown, Some(true));
        assert!(crate::Interaction::Permit::Acquire(&Base, LeaseTime).is_err());
    }
}
