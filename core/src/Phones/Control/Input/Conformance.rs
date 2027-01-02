//! Substitute only the external receiver. Each factory returns its production
//! session, including its admission, encoding, cancellation and release path.
use super::*;
use crate::Screens::{
    Capabilities, Discovery, Equipment, InputBackend, Missing, Offer, Ownership,
    Playback::{self, Event, Output},
};
use ArmillaryProtocol::ScreenComponent;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use tokio::time::timeout;

/// What the receiver holds down when the contract is interrupted.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Held {
    Key,
    Moving,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Case {
    Complete,
    Cancel,
    #[cfg(target_os = "linux")]
    Emergency,
    Disconnect,
    Timeout,
}

pub(super) struct Receiver {
    Case: Case,
    Down: AtomicUsize,
    Up: AtomicUsize,
    Started: tokio::sync::Notify,
    Events: std::sync::Mutex<Vec<Value>>,
}
tokio::task_local!(pub(super) static Trace: Arc<Receiver>);
impl Receiver {
    fn New(Case: Case) -> Arc<Self> {
        Arc::new(Self {
            Case,
            Down: 0.into(),
            Up: 0.into(),
            Started: Default::default(),
            Events: Default::default(),
        })
    }
    pub(super) fn Press(&self) -> bool {
        self.Down.fetch_add(1, SeqCst);
        self.Started.notify_one();
        self.Case != Case::Disconnect
    }
    pub(super) fn Release(&self) {
        self.Up.fetch_add(1, SeqCst);
    }
    pub(super) async fn Invoke(&self, C: &Value) -> Outcome<Value> {
        match C["Action"].as_str() {
            Some("CheckExternal") if C["Expected"] == "Swipe" => {
                Ok(json!({"Colors":"0".repeat(4096)}))
            }
            Some("CheckExternal") => Ok(json!("Ready")),
            Some("VerifyExternal") => Ok(json!("Done")),
            Some("Key" | "Swipe") => {
                // Atomic bridge calls own both edges inside one invocation.
                struct Atomic<'a>(&'a Receiver);
                impl Drop for Atomic<'_> {
                    fn drop(&mut self) {
                        self.0.Release()
                    }
                }
                let _Scope = Atomic(self);
                if !self.Press() {
                    return Err(Unknown());
                }
                if self.Case != Case::Complete {
                    std::future::pending::<()>().await
                }
                Ok(json!("Done"))
            }
            _ => Err(Deny()),
        }
    }
}

struct Peripheral;
impl Discovery<Binding> for Peripheral {
    fn Id(&self) -> &'static str {
        "Peripheral"
    }
    fn Discover<'a>(&'a self, B: &'a Binding) -> BoxFuture<'a, Vec<Offer>> {
        Box::pin(async move {
            vec![
                Registry::Item(B, self.Id(), Self::Declaration())
                    .WithMotion()
                    .WithLoop(crate::Screens::LoopOptions {
                        Steps: &["1", "9", "256"],
                        ..Default::default()
                    }),
            ]
        })
    }
}
impl Peripheral {
    fn Declaration() -> Capabilities {
        Capabilities {
            KeyboardKeys: 4,
            DoubleClick: true,
            RelativeRange: 127,
            Buttons: 3,
            Wheel: true,
            ..Default::default()
        }
    }
}
impl InputBackend<Binding> for Peripheral {
    type Session = Box<dyn Driver>;
    fn Fixture(&self) -> (Capabilities, Self::Session) {
        (Self::Declaration(), Box::new(Self))
    }
    fn Open<'a>(
        &'a self,
        _: &'a Binding,
        _: &'a ScreenComponent,
        _: Ownership,
    ) -> BoxFuture<'a, std::result::Result<Self::Session, Missing>> {
        Box::pin(async { Ok(Box::new(Self) as Self::Session) })
    }
}
impl Output<Value> for Peripheral {
    fn Send<'a>(&'a self, V: Option<&'a Value>) -> BoxFuture<'a, std::result::Result<(), Missing>> {
        Box::pin(async move {
            Trace.with(|R| {
                if let Some(Event) = V {
                    R.Events.lock().unwrap().push(Event.clone());
                    if !R.Press() {
                        return Err(Missing::Input);
                    }
                } else {
                    R.Release()
                }
                Ok(())
            })
        })
    }
    fn Stopped(&self) -> BoxFuture<'_, ()> {
        Box::pin(std::future::pending())
    }
    fn Abort(&self) {
        Trace.with(|R| R.Release())
    }
}
impl Driver for Peripheral {
    fn Prepare<'a>(&'a self, _: Endpoint<'a>, Input: Intent) -> Outcome<Issue<'a>> {
        let Commands = Input
            .Batch
            .ok_or_else(Deny)?
            .Translate(|E| match E {
                Event::KeyName(Name) => Ok(json!(["Key", Name])),
                Event::KeyCode(Code) => Ok(json!(["Code", Code])),
                Event::Character(Letter) => Ok(json!(["Byte", *Letter as u32])),
                Event::Position {
                    At,
                    Mode: crate::Screens::Positioning::Relative,
                    ..
                } => Ok(json!(["Relative", At.X, At.Y])),
                Event::Button(B) => Ok(json!(["Button", B])),
                Event::Wheel(N) => Ok(json!(["Wheel", N])),
                _ => Err(Missing::Input),
            })
            .map_err(|_| Deny())?;
        Ok(Box::pin(async move {
            match Playback::Play(
                self,
                &Commands,
                || true,
                Instant::now() + Duration::from_secs(1),
            )
            .await
            {
                Ok(()) => Delivery::Verified,
                Err(_) => Delivery::Unconfirmed,
            }
        }))
    }
}

async fn Contract(
    Factory: &dyn InputBackend<Binding, Session = Box<dyn Driver>>,
    Held: Held,
    Case: Case,
) {
    let R = Trace.with(Arc::clone);
    let (mut Input, Driver) = Factory.Fixture();
    if Held == Held::Moving {
        Input.CalibrationPending = false;
    }
    let Equipment = Equipment {
        Input,
        Source: Capabilities {
            PositionFeedback: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let (From, To) = (json!({"X":10,"Y":20}), json!({"X":80,"Y":170}));
    let (Action, Command) = match Held {
        Held::Key => (
            json!({"Kind":"Key","Name":"Back"}),
            json!({"Action":"Key","Key":"Back"}),
        ),
        Held::Moving if Equipment.Input.Contacts > 1 => (
            json!({"Kind":"Touch","DurationMs":400,"Contacts":[{"Start":From,"End":To},{"Start":To,"End":From}]}),
            json!({"Check":{}}),
        ),
        Held::Moving => (
            json!({"Kind":"Drag","Point":From,"End":To,"Button":"Left","DurationMs":400}),
            json!({"Check":{}}),
        ),
    };
    let Action: ScreenAction = serde_json::from_value(Action).unwrap();
    let mut Component = ScreenComponent {
        Driver: Factory.Id().into(),
        Endpoint: "test".into(),
        Settings: Default::default(),
    };
    const InterruptAfter: Duration = Duration::from_millis(90);
    if Held == Held::Key && Case == Case::Timeout {
        // The default 65–110 ms hold can finish before the timeout under test.
        Component.Settings.insert("HoldMs".into(), "150-250".into());
    }
    let mut Counter = ArmillaryKernel::Screen::Control::New(
        ArmillaryKernel::Screen::LoopPolicy::Read(&Component).unwrap(),
        std::time::Instant::now(),
    );
    let Timing = MotionPolicy::Read(&Component).unwrap();
    let Mutate = |Value: Value| serde_json::from_value::<ScreenAction>(Value).unwrap();
    let P = json!({"X":1,"Y":1});
    for (Action, Code) in [
        (
            json!({"Kind":"Open","Application":"example.app"}),
            Missing::Applications,
        ),
        (
            json!({"Kind":"Touch","Contacts":vec![json!({"Start":P});3],"DurationMs":80}),
            Missing::Touch,
        ),
    ] {
        if Code == Missing::Touch && Equipment.Input.Contacts >= 3 {
            continue;
        }
        let Error = crate::Screens::Loop::Admit(&mut Counter, &Equipment, &Mutate(Action), Timing)
            .err()
            .expect("unsupported action was admitted");
        assert_eq!(Error, crate::Screens::Blocked::Capability(Code));
        let Fault = Cycle::Failure(Error);
        assert_eq!(Fault.Code, "Phone.Denied");
        assert!(Fault.Message.contains(&format!("{Code:?}")));
    }
    let Home = tempfile::tempdir().unwrap();
    let Base = Paths(Home.path(), "test");
    let Guard = Interrupt::Guard {
        Channel: Default::default(),
        CallId: "sample",
        Base: &Base,
        Registration: "local",
        Policy: None,
    };
    let Endpoint = Endpoint {
        Guard: &Guard,
        Transport: "test",
        Component: TestBridge,
    };
    let (_, _, Batch) =
        crate::Screens::Loop::Admit(&mut Counter, &Equipment, &Action, Timing).unwrap();
    if Case == Case::Timeout {
        assert!(
            Batch.Duration() > InterruptAfter,
            "{} {Held:?}",
            Factory.Id()
        );
    }
    let Intent = Intent {
        Command,
        Action: Some(Action),
        Batch: Some(Batch),
        Mapping: Some(Arc::new(Calibration::Cache::Measured(100, 200))),
    };
    // Interrupt a movement between two of its samples, never before the first.
    let Underway = async {
        R.Started.notified().await;
        if Held == Held::Moving {
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
    };
    let mut Work = Driver.Prepare(Endpoint, Intent).unwrap();
    let Started = Instant::now();
    match Case {
        Case::Complete => assert!(matches!(Work.as_mut().await, Delivery::Verified)),
        Case::Disconnect => assert!(matches!(Work.as_mut().await, Delivery::Unconfirmed)),
        #[cfg(target_os = "linux")]
        Case::Emergency => {
            let Permit = Permit::Acquire(&Base, Duration::from_secs(5)).unwrap();
            let mut Stop = Permit.Subscribe(&Base);
            tokio::select! {
                ()=Underway=>{},
                _=&mut Work=>panic!("input ended before emergency stop")
            }
            crate::Screens::Emergency::Tests::SendChord(Base.parent().unwrap());
            tokio::select! {
                Result=Stop.changed()=>assert!(Result.is_err()),
                _=&mut Work=>panic!("lost emergency stop"),
            }
        }
        Case::Cancel => tokio::select! {
            ()=Underway=>{},
            _=&mut Work=>panic!("input ended before cancellation")
        },
        Case::Timeout => assert!(
            timeout(InterruptAfter, Work.as_mut()).await.is_err(),
            "{} {Held:?} ended before interruption",
            Factory.Id()
        ),
    }
    drop(Work);
    let Bound = Duration::from_millis(u64::from(Equipment.Input.ResetTimeoutMs.max(100)));
    timeout(Bound, async {
        while R.Up.load(SeqCst) == 0 {
            tokio::task::yield_now().await
        }
    })
    .await
    .unwrap();
    let Sent = R.Down.load(SeqCst);
    assert_eq!(R.Up.load(SeqCst), 1);
    match Held {
        Held::Key => assert_eq!(Sent, 1),
        Held::Moving => {
            assert!(Sent >= 1);
            // No sample may follow the release and press the target again.
            tokio::time::sleep(Duration::from_millis(40)).await;
            assert_eq!((R.Down.load(SeqCst), R.Up.load(SeqCst)), (Sent, 1));
        }
    }
    if Equipment.Input.ResetTimeoutMs > 0 {
        assert!(Started.elapsed() <= Bound)
    }
}

#[tokio::test]
async fn EveryFactoryReleasesOnCompletionCancellationDisconnectAndTimeout() {
    let mut Drivers = Registry::Builtins();
    Drivers.Inputs.push(&Peripheral);
    for Factory in Drivers.Inputs {
        for Held in [Held::Key, Held::Moving] {
            for Case in [
                Case::Complete,
                Case::Cancel,
                #[cfg(target_os = "linux")]
                Case::Emergency,
                Case::Disconnect,
                Case::Timeout,
            ] {
                let Probe = Receiver::New(Case);
                timeout(
                    Duration::from_secs(4),
                    Trace.scope(Probe, Contract(Factory, Held, Case)),
                )
                .await
                .unwrap();
            }
        }
    }
}

struct Feedback;
impl Discovery<Binding> for Feedback {
    fn Id(&self) -> &'static str {
        "Feedback"
    }
    fn Discover<'a>(&'a self, B: &'a Binding) -> BoxFuture<'a, Vec<Offer>> {
        Box::pin(async move {
            vec![Registry::Item(
                B,
                self.Id(),
                Capabilities {
                    PositionFeedback: true,
                    ..Default::default()
                },
            )]
        })
    }
}
fn Kit() -> (
    Binding,
    crate::Screens::Registry<Feedback, Peripheral, Feedback>,
) {
    (
        serde_json::from_str(super::Tests::Legacy).unwrap(),
        crate::Screens::Registry {
            Sources: vec![Feedback],
            Inputs: vec![Peripheral],
            Extras: vec![],
        },
    )
}

#[tokio::test]
async fn PeripheralCatalog() {
    use std::io::Write;
    let (Receiver, Drivers) = Kit();
    let Catalog = Drivers.Scan(&Receiver).await.unwrap().Catalog;
    assert_eq!(Catalog.Items.len(), 2);
    let Limit = Catalog.Items[1]
        .Parameters
        .iter()
        .find(|P| P.Name == "StepLimit")
        .unwrap();
    assert_eq!(Limit.Choices, ["1", "9", "256"]);
    let mut Output = std::io::stdout();
    writeln!(Output, "ScreenCatalog {}", json!(Catalog)).unwrap();
}

#[tokio::test]
#[ignore = "takes validated Host dispatches from the screen integration test"]
async fn ReceivePlannedSteps() {
    use ArmillaryKernel::Screen::{Control, LoopPolicy};
    let (Context, Drivers) = Kit();
    let Listing = Drivers.Scan(&Context).await.unwrap();
    let Wire: Vec<Value> =
        serde_json::from_str(&std::env::var("ARMILLARY_TEST_DISPATCHES").unwrap()).unwrap();
    assert_eq!(Wire.len(), 9);
    let Home = tempfile::tempdir().unwrap();
    let Base = Paths(Home.path(), "test");
    let Policy=serde_json::from_value(json!({"Activity":"sample.Main","Elements":[],"Display":{"Socket":Home.path().join("feed")}})).unwrap();
    let Guard = Interrupt::Guard {
        Channel: Default::default(),
        CallId: "probe",
        Base: &Base,
        Registration: "fixture",
        Policy: Some(&Policy),
    };
    let Link = Endpoint {
        Guard: &Guard,
        Transport: "fixture",
        Component: TestBridge,
    };
    let Permit = Permit::Acquire(&Base, LeaseTime).unwrap();
    let Probe = Receiver::New(Case::Complete);
    Trace
        .scope(Probe.clone(), async {
            let Requests = Wire
                .into_iter()
                .map(|V| {
                    ValidateDocument("PhoneDispatch", &V).unwrap();
                    serde_json::from_value::<PhoneDispatch>(V).unwrap()
                })
                .collect::<Vec<_>>();
            let First = &Requests[0];
            let Config = First.Screen.as_ref().unwrap();
            let Selected = Drivers
                .Compose::<Binding>(&Listing.Catalog, Config)
                .unwrap();
            let mut Current = Connected::Default();
            Current.Equipment = Some(Listing.Equipment(Config).unwrap());
            Current.Input = Some(
                Selected
                    .Input
                    .Open(
                        &Context,
                        &Config.Input,
                        Ownership::Retain(&Permit, &Base).unwrap(),
                    )
                    .await
                    .unwrap(),
            );
            Current.Config = First.Screen.clone();
            Current.Limits = Some(Arc::new(std::sync::Mutex::new(Control::New(
                LoopPolicy::Read(&Config.Input).unwrap(),
                std::time::Instant::now(),
            ))));
            for (Index, Request) in Requests.iter().enumerate() {
                assert_eq!(Request.Screen, First.Screen);
                assert_eq!(Request.ConnectionId, First.ConnectionId);
                assert!(Payload(Request).unwrap().is_none());
                let Step = Request.Step.as_ref().unwrap();
                assert_eq!(Step.Frame.Number, Index as u64 + 6);
                Current.Frame = Some(Step.Frame.clone());
                let mut View = Observation::New("view".into());
                View.Id = Step.Frame.ObservationId.clone();
                let Page = Page {
                    Package: Request.Package.clone(),
                    Visual: Some(json!({"ControlPoint":{"X":500,"Y":500}})),
                    Business: None,
                    Viewed: false,
                    View,
                };
                Current.Admit(&Request.Action, None).unwrap();
                let Input = Write::Step(&Request.Package, Step);
                let Before = Probe.Up.load(SeqCst);
                let Began = Instant::now();
                let Output = Current.Prepare(Link, Input, Some(&Page)).unwrap().await;
                assert!(matches!(Output, Delivery::Verified));
                assert!(Current.Prepare(Link, Input, Some(&Page)).is_err());
                let E = std::mem::take(&mut *Probe.Events.lock().unwrap());
                let At = json!(["Relative", 4, 5]);
                let Left = json!(["Button", "Left"]);
                match Index {
                    0 => assert_eq!(E, [At]),
                    1 => assert_eq!(E, [json!(["Key", "Ctrl+A"])]),
                    2 => assert_eq!(E, [json!(["Code", 47])]),
                    3 => assert_eq!(E, [At, json!(["Wheel", -1]), json!(["Wheel", -1])]),
                    4 => assert_eq!(E, [At, json!(["Button", "Right"])]),
                    5 => assert_eq!(E, [At, Left.clone(), Left]),
                    6 => {
                        assert_eq!(E, [At, Left]);
                        assert!(Began.elapsed() >= Duration::from_millis(700));
                    }
                    7 => assert_eq!(E, [json!(["Byte", 65]), json!(["Byte", 122])]),
                    8 => {
                        assert_eq!(E[..2], [At, Left]);
                        assert!(E.len() > 3);
                        assert_eq!(E.last(), Some(&json!(["Relative", 2, 3])));
                    }
                    _ => panic!(),
                }
                assert_eq!(
                    Probe.Up.load(SeqCst) - Before,
                    if matches!(Index, 5 | 7) { 2 } else { 1 }
                );
            }
            assert!(Current.Admit(&PhoneAction::Observe, None).is_err());
        })
        .await;
}
