use super::*;
use Motion::*;

#[test]
fn SelectByCapabilitiesAndRequireFeedback() {
    let mut Input = Capabilities {
        Contacts: 1,
        TouchRange: 512,
        AbsoluteRange: 100,
        RelativeRange: 10,
        ..Default::default()
    };
    let mut Source = Capabilities::default();
    assert_eq!(Input.Position(&Source), Ok(Positioning::Touch));
    Input.CalibrationPending = true;
    assert_eq!(Input.Position(&Source), Err(Missing::Calibration));
    Input.AbsoluteRange = 0;
    assert_eq!(Input.Position(&Source), Err(Missing::Calibration));
    Input.CalibrationPending = false;
    Input.AbsoluteRange = 100;
    Input.Contacts = 0;
    assert_eq!(Input.Position(&Source), Ok(Positioning::Absolute));
    Input.AbsoluteRange = 0;
    assert_eq!(Input.Position(&Source), Err(Missing::PositionFeedback));
    Source.PositionFeedback = true;
    assert_eq!(Input.Position(&Source), Ok(Positioning::Relative));
    Input.RelativeRange = 0;
    assert_eq!(Input.Position(&Source), Err(Missing::Pointer));
}
#[test]
fn CalibrationBelongsToOneGeometryAndRegistration() {
    let Scene = Geometry {
        Width: 101,
        Height: 201,
        Rotation: 0,
        Generation: 1,
    };
    let mut Points = [
        Pixel { X: 10, Y: 20 },
        Pixel { X: 90, Y: 20 },
        Pixel { X: 10, Y: 180 },
        Pixel { X: 90, Y: 180 },
        Pixel { X: 50, Y: 100 },
    ];
    let Map = Scene.Measure(Points).unwrap();
    assert_eq!(
        Map.Map(Scene, Points[4], 1000).unwrap(),
        Pixel { X: 500, Y: 500 }
    );
    for Other in [
        Geometry {
            Generation: 2,
            ..Scene
        },
        Geometry {
            Rotation: 90,
            ..Scene
        },
        Geometry {
            Height: 99,
            ..Scene
        },
    ] {
        assert_eq!(Map.Map(Other, Points[4], 1000), Err(Missing::Calibration));
    }
    Points[2].X += 6;
    assert!(Scene.Measure(Points).is_ok());
    Points[2].X += 1;
    let Evidence = Scene.Inspect(Points).unwrap();
    assert_eq!(Evidence.Errors, [0., 0., 7., 0., 0.]);
    assert_eq!(Evidence.Limit, 6.);
    assert!(Evidence.Accept().is_err());
    assert!(Scene.Measure(Points).is_err());
}
#[test]
fn AdjacentButtonsKeepTheirMarginAndExclusions() {
    let Button = Region {
        First: Pixel { X: 1, Y: 1 },
        Last: Pixel { X: 13, Y: 11 },
    };
    let Denied = Region {
        First: Pixel { X: 8, Y: 0 },
        Last: Pixel { X: 14, Y: 14 },
    };
    for X in 0..=255 {
        let Draw = Offset(
            Pixel { X: 7, Y: 6 },
            Some(Button),
            Button,
            &[Denied],
            20,
            [X * 257, 32768],
        )
        .unwrap();
        assert!((3..=7).contains(&Draw.X));
        assert_eq!(Draw.Y, 6);
    }
    assert!(Offset(Button.First, Some(Button), Button, &[], 3, [0, 0]).is_err());
    assert!(Offset(Pixel { X: 8, Y: 3 }, None, Button, &[Denied], 1, [0, 0]).is_err());
    assert_eq!(Delay(10, 20, false, 65535).unwrap(), 20);
    assert!(Delay(15, 5, false, 1).is_err());
}

use ArmillaryKernel::Screen::{Control, Disposition, Refusal};
use ArmillaryProtocol::{ScreenMode, ScreenStep};
use serde_json::json;
use std::time::{Duration, Instant};

struct Fixture(&'static str, Capabilities);
impl Discovery<()> for Fixture {
    fn Id(&self) -> &'static str {
        self.0
    }
    fn Discover<'a>(&'a self, _: &'a ()) -> BoxFuture<'a, Vec<Offer>> {
        Box::pin(async move {
            vec![Offer {
                Title: self.0.into(),
                Endpoint: "slot".into(),
                Capabilities: self.1.clone(),
                Parameters: vec![],
            }]
        })
    }
}
impl PictureSource<(), u64> for Fixture {
    type Image = Vec<u8>;
    fn Sample<'a>(
        &'a self,
        Part: Option<&'a ScreenComponent>,
        Number: u64,
    ) -> BoxFuture<'a, Result<VideoFrame<Vec<u8>>, Missing>> {
        Box::pin(async move {
            if Part.is_none_or(|P| P.Endpoint != "slot") {
                return Err(Missing::Source);
            }
            Ok(VideoFrame {
                Width: 8,
                Height: 5,
                Number,
                Rotation: 0,
                Picture: vec![0; 40],
                Audio: None,
            })
        })
    }
}

fn Step() -> ScreenStep {
    let Id = uuid::Uuid::new_v4().to_string();
    serde_json::from_value(
        json!({"Version":"1","TargetId":"test","ConnectionId":Id,"Generation":1,
        "Frame":{"ObservationId":Id,"Number":1,"Space":"FramePixels","Width":8,"Height":5},
        "Action":{"Kind":"Click","Button":"Left","Point":{"X":1,"Y":3}}}),
    )
    .unwrap()
}
fn Counter(Mode: ScreenMode, Steps: u64, Time: Duration) -> Control {
    Control::New(
        ArmillaryKernel::Screen::LoopPolicy {
            Mode,
            Steps,
            Time,
            Revision: 1,
        },
        Instant::now(),
    )
}
#[tokio::test]
async fn RegisteredReplacementsDriveTheSameFramesWithoutModelChecks() {
    let Drivers = Registry {
        Sources: vec![Fixture(
            "Image",
            Capabilities {
                PositionFeedback: true,
                ..Default::default()
            },
        )],
        Inputs: vec![
            Fixture(
                "One",
                Capabilities {
                    Contacts: 2,
                    TouchRange: 100,
                    ..Default::default()
                },
            ),
            Fixture(
                "Two",
                Capabilities {
                    AbsoluteRange: 600,
                    Buttons: 1,
                    ..Default::default()
                },
            ),
            Fixture(
                "Three",
                Capabilities {
                    RelativeRange: 50,
                    Buttons: 3,
                    ..Default::default()
                },
            ),
        ],
        Extras: vec![Fixture(
            "Copy",
            Capabilities {
                Clipboard: true,
                ..Default::default()
            },
        )],
    };
    let Inventory = Drivers.Scan(&()).await.unwrap();
    for (Driver, Position) in [
        ("One", Positioning::Touch),
        ("Two", Positioning::Absolute),
        ("Three", Positioning::Relative),
    ] {
        let Part = |Name: &str| json!({"Driver":Name,"Endpoint":"slot","Settings":{}});
        let Config: ScreenConfiguration =
            serde_json::from_value(json!({"TargetId":"test","BindingRevision":2,"Revision":1,
            "Name":"Screen","Source":Part("Image"),"Input":Part(Driver),"Extras":[Part("Copy")]}))
            .unwrap();
        let Target = Drivers.Compose::<()>(&Inventory.Catalog, &Config).unwrap();
        assert_eq!(Target.Input.Id(), Driver);
        let Equipment = Inventory.Equipment(&Config).unwrap();
        let Text = serde_json::from_value(json!({"Kind":"Type","Text":"字"})).unwrap();
        assert_eq!(Equipment.Plan(&Text), Ok(Method::Clipboard));
        let mut Step = Step();
        let mut Limits = Counter(ScreenMode::Drive, 3, Duration::from_secs(5));
        for N in 1..=3 {
            let Frame = Target.Source.Sample(Some(&Config.Source), N).await.unwrap();
            assert_eq!(
                u64::from(Frame.Width) * u64::from(Frame.Height),
                Frame.Picture.len() as u64
            );
            Step.Frame.Number = Frame.Number;
            Step.Frame.ObservationId = uuid::Uuid::new_v4().to_string();
            let (Disposition, Method, _) =
                Loop::Admit(&mut Limits, &Equipment, &Step.Action, DefaultPolicy()).unwrap();
            assert_eq!(
                (Disposition, Method),
                (Disposition::Input, Method::Position(Position))
            );
        }
        assert!(matches!(
            Loop::Admit(&mut Limits, &Equipment, &Step.Action, DefaultPolicy()),
            Err(Blocked::Frame(Refusal::Exhausted))
        ));
    }
}
#[test]
fn MissingCapabilityOrTimeLimitNeverStartsInput() {
    let mut Limits = Counter(ScreenMode::Drive, 1, Duration::ZERO);
    let mut Gear = Equipment::default();
    assert!(matches!(
        Loop::Admit(&mut Limits, &Gear, &Step().Action, DefaultPolicy()),
        Err(Blocked::Capability(Missing::Pointer))
    ));
    Gear.Input.Contacts = 1;
    Gear.Input.TouchRange = 100;
    assert!(matches!(
        Loop::Admit(&mut Limits, &Gear, &Step().Action, DefaultPolicy()),
        Err(Blocked::Frame(Refusal::Exhausted))
    ));
}

#[tokio::test]
async fn DuplicateFactoriesCannotReplaceApprovedDrivers() {
    let Registry = Registry {
        Sources: vec![
            Fixture("Name", Capabilities::default()),
            Fixture("Name", Capabilities::default()),
        ],
        Inputs: Vec::<Fixture>::new(),
        Extras: Vec::<Fixture>::new(),
    };
    assert!(matches!(
        Registry.Scan(&()).await,
        Err(Missing::InvalidConfiguration)
    ));
}

fn DefaultPolicy() -> MotionPolicy {
    MotionPolicy::Read(&ScreenComponent {
        Driver: "fixture".into(),
        Endpoint: "lab".into(),
        Settings: Default::default(),
    })
    .unwrap()
}

#[test]
fn MotionParametersAreFiniteAndRespectAllModes() {
    let mut Policy = DefaultPolicy();
    let mut Paths = std::collections::BTreeSet::new();
    for Curve in [
        Curve::AccelerateDecelerate,
        Curve::Fast,
        Curve::Absolute,
        Curve::Linear,
        Curve::Decelerate,
        Curve::Uniform,
    ] {
        Policy.Curve = Curve;
        let Path = Policy.Path(350, 10).unwrap();
        assert_eq!(Path.last(), Some(&[350, 10000]));
        assert!(
            Path.windows(2)
                .all(|W| W[0][0] < W[1][0] && W[0][1] <= W[1][1])
        );
        match Curve {
            Curve::Linear => assert!(
                Path.iter()
                    .enumerate()
                    .all(|(I, P)| P[1] == (I as u32 + 1) * 1000)
                    && Path.len() == 10
            ),
            Curve::Uniform => assert_eq!(Path.len(), 350_u32.div_ceil(16) as usize),
            _ => (),
        }
        assert!(Paths.insert(Path));
    }
    Policy.TimeoutMs = 120;
    assert_eq!(Policy.Path(121, 10), Err(Missing::Timeout));
    assert_eq!(
        Policy
            .Wheel(-3)
            .unwrap()
            .iter()
            .map(|(N, _)| *N)
            .collect::<Vec<_>>(),
        [-1, -1, -1]
    );
    Policy.FastWheel = true;
    assert_eq!(Policy.Wheel(258).unwrap(), [(127, 0), (127, 0), (4, 0)]);
    assert!(Policy.Wheel(i32::MIN).is_err());
    let Sample = |Short| {
        (0..=u16::MAX)
            .step_by(100)
            .map(|N| u64::from(Delay(40, 180, Short, N).unwrap()))
            .sum::<u64>()
    };
    assert!(Sample(true) < Sample(false));
    let Area = Region {
        First: Pixel { X: 0, Y: 0 },
        Last: Pixel { X: 100, Y: 100 },
    };
    let Anchor = Pixel { X: 25, Y: 25 };
    Policy.Radius = 12;
    Policy.MaximumOffset = 1;
    for _ in 0..64 {
        let P = Policy.Pick(Anchor, Some(Area), Area, &[]).unwrap();
        assert!(P.X.abs_diff(Anchor.X) + P.Y.abs_diff(Anchor.Y) <= 1);
    }
}

#[test]
fn EveryActionConsumesOneAdmittedFrameAndTerminatesAtDone() {
    use Playback::Event;
    let mut Step = Step();
    let Point = json!({"X":1,"Y":2});
    let End = json!({"X":6,"Y":4});
    let Actions = [
        json!({"Kind":"Move","Point":Point}),
        json!({"Kind":"Click","Point":Point,"Button":"Left"}),
        json!({"Kind":"DoubleClick","Point":Point,"Button":"Right"}),
        json!({"Kind":"Drag","Point":Point,"End":End,"Button":"Left","DurationMs":280}),
        json!({"Kind":"LongPress","Point":Point,"DurationMs":800}),
        json!({"Kind":"Scroll","Point":Point,"Steps":-3}),
        json!({"Kind":"Touch","Contacts":[{"Start":Point,"End":End},{"Start":End,"End":Point}],"DurationMs":240}),
        json!({"Kind":"Key","Name":"Ctrl+A"}),
        json!({"Kind":"Type","Text":"abc"}),
        json!({"Kind":"Wait","DurationMs":42}),
        json!({"Kind":"Open","Application":"example.app"}),
        json!({"Kind":"Say","Text":"Ready"}),
        json!({"Kind":"Done"}),
    ];
    let Gear = Equipment {
        Input: Capabilities {
            Contacts: 2,
            TouchRange: 200,
            DoubleClick: true,
            KeyboardKeys: 6,
            Buttons: 5,
            Wheel: true,
            AbsoluteRange: 120,
            ..Default::default()
        },
        Extras: vec![Capabilities {
            Applications: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    for Mode in [
        ScreenMode::Guide,
        ScreenMode::DryRun,
        ScreenMode::Drive,
        ScreenMode::Background,
    ] {
        let mut Limits = Counter(Mode.clone(), 20, Duration::from_secs(20));
        for (I, Action) in Actions.iter().enumerate() {
            Step.Action = serde_json::from_value(Action.clone()).unwrap();
            Step.Frame.Number += 1;
            Step.Frame.ObservationId = uuid::Uuid::new_v4().to_string();

            let (Disposition, _, Batch) =
                Loop::Admit(&mut Limits, &Gear, &Step.Action, DefaultPolicy()).unwrap();
            if matches!(Mode, ScreenMode::Guide | ScreenMode::DryRun) && !matches!(I, 11 | 12) {
                assert_eq!(Disposition, Disposition::Preview);
                assert!(Batch.Events.is_empty());
            } else {
                let Events = &Batch.Events;
                assert!(!Events.is_empty());
                match I {
                    2 => assert_eq!(
                        Events
                            .iter()
                            .filter(|E| matches!(E, Event::Release))
                            .count(),
                        2
                    ),
                    3 => assert_eq!(Batch.Duration(), Duration::from_millis(280)),
                    4 => assert_eq!(Batch.Duration(), Duration::from_millis(800)),
                    5 => assert_eq!(
                        Events
                            .iter()
                            .filter(|E| matches!(E, Event::Wheel(-1)))
                            .count(),
                        3
                    ),
                    6 => assert!(
                        matches!(&Events[Events.len()-2],Event::Contacts(P) if P==&[Pixel{X:6,Y:4},Pixel{X:1,Y:2}])
                    ),
                    8 => assert_eq!(
                        Events
                            .iter()
                            .filter(|E| matches!(E, Event::Character(_)))
                            .count(),
                        3
                    ),
                    9 => assert_eq!(Disposition, Disposition::Wait),
                    11 => assert_eq!(Disposition, Disposition::Say),
                    12 => assert_eq!(Disposition, Disposition::Done),
                    _ => assert_eq!(Disposition, Disposition::Input),
                }
            }
        }
        Step.Frame.Number += 1;
        assert!(Loop::Admit(&mut Limits, &Gear, &Step.Action, DefaultPolicy()).is_err());
    }
}

#[tokio::test]
async fn CancelledOrTimedOutPlaybackAbortsOnlyTheAcquiredOutput() {
    use Playback::*;
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
    struct Receiver(AtomicU32, tokio::sync::Notify);
    impl Output<u32> for Receiver {
        fn Send<'a>(&'a self, E: Option<&'a u32>) -> BoxFuture<'a, Result<(), Missing>> {
            Box::pin(async move {
                self.0.store(E.copied().map_or(0, |V| V), SeqCst);
                Ok(())
            })
        }
        fn Stopped(&self) -> BoxFuture<'_, ()> {
            Box::pin(self.1.notified())
        }
        fn Abort(&self) {
            self.0.store(0, SeqCst);
        }
    }
    let Out = Receiver(AtomicU32::new(0), Default::default());
    let Operator = Receiver(AtomicU32::new(7), Default::default());
    let Commands = [
        Command::Send(1),
        Command::Delay(Duration::from_secs(5)),
        Command::Release,
    ];
    let Deadline = || tokio::time::Instant::now() + Duration::from_millis(45);
    let mut Work = Box::pin(Play(&Out, &Commands, || true, Deadline()));
    assert!(futures_util::poll!(&mut Work).is_pending());
    assert_eq!(Out.0.load(SeqCst), 1);
    drop(Work);
    assert_eq!(Out.0.load(SeqCst), 0);
    let mut Hold = Box::pin(Play(
        &Out,
        &Commands,
        || true,
        tokio::time::Instant::now() + Duration::from_secs(6),
    ));
    assert!(futures_util::poll!(&mut Hold).is_pending());
    assert_eq!(Out.0.load(SeqCst), 1);
    Out.1.notify_one();
    assert_eq!(
        futures_util::poll!(&mut Hold),
        std::task::Poll::Ready(Err(Missing::Target))
    );
    assert_eq!(Out.0.load(SeqCst), 0);
    assert_eq!(Operator.0.load(SeqCst), 7);
    assert_eq!(
        Play(&Out, &Commands, || true, Deadline()).await,
        Err(Missing::Timeout)
    );
    assert_eq!(Out.0.load(SeqCst), 0);
    assert_eq!(
        Play(&Out, &Commands, || Out.0.load(SeqCst) == 0, Deadline()).await,
        Err(Missing::Target)
    );
    assert_eq!(Out.0.load(SeqCst), 0);
    assert_eq!(Operator.0.load(SeqCst), 7);
}

#[test]
fn OnlyEqualTitlesNameTheirPlace() {
    let Item = |Title: &str, Place: &str| {
        let Offer = Offer {
            Endpoint: Place.into(),
            Title: Title.into(),
            Capabilities: Capabilities::default(),
            Parameters: vec![],
        };
        (Offer, Some(Place.to_owned()))
    };
    let Offers = Distinguish(vec![
        Item("Card", "USB 2-5"),
        Item("Card", "USB 2-6"),
        Item("Lens", "USB 1-1"),
    ]);
    let Titles: Vec<_> = Offers.iter().map(|Offer| Offer.Title.as_str()).collect();
    assert_eq!(Titles, ["Card (USB 2-5)", "Card (USB 2-6)", "Lens"]);
}
