//! Whole steps against a drawn desktop and a helper that writes down what it is sent.
use super::super::{DesktopPart, VideoFrame};
use super::*;
use image::{Rgb, RgbImage};
use std::{
    process::Stdio,
    sync::{
        Mutex as Lock,
        atomic::{AtomicBool, Ordering},
    },
};

struct Desk {
    /// Colored blocks on a dark desktop: left, top and side.
    Blocks: Lock<Vec<(u32, u32, u32)>>,
    Log: PathBuf,
    /// Whether the picture shows the pointer of a second monitor.
    Arrow: AtomicBool,
    /// Whether this is the computer's own system instead of hardware beside it.
    System: AtomicBool,
}
fn Sent(Log: &Path) -> Vec<Value> {
    std::fs::read_to_string(Log).map_or_else(
        |_| vec![],
        |Text| {
            Text.lines()
                .map(|Line| serde_json::from_str(Line).unwrap())
                .collect()
        },
    )
}
/// Where the reports leave the pointer, in pixels of the picture. Absolute
/// positions span a monitor to the left of it. A count is half a pixel.
fn Pointed(Reports: &[Value]) -> (f64, f64) {
    Reports.iter().fold((0.0, 0.0), |At, Report| {
        let Report = &Report["Send"];
        let Number = |Value: &Value| Value.as_f64().unwrap();
        if let Some(Place) = Report["AbsolutePointer"].get("Position") {
            let Part = |Axis: &str| Number(&Place[Axis]) / 4095.0;
            (Part("X") * 399.0 - 400.0, Part("Y") * 199.0)
        } else if let Some(Across) = Report["Pointer"].get("X") {
            let Y = At.1 + Number(&Report["Pointer"]["Y"]) / 2.0;
            let X = At.0 + Number(Across) / 2.0;
            (X.clamp(-400.0, 399.0), Y.clamp(0.0, 199.0))
        } else {
            At
        }
    })
}
impl Discovery<()> for Desk {
    fn Id(&self) -> &'static str {
        "Desk"
    }
    fn Discover<'a>(&'a self, _: &'a ()) -> BoxFuture<'a, Vec<Offer>> {
        Box::pin(async {
            let System = self.System.load(Ordering::Relaxed);
            let Right = DesktopPart::Of([1920, 0, 1920, 1080], [0, 0, 3840, 1080]).unwrap();
            vec![
                Offer {
                    Endpoint: "one".into(),
                    Title: "Desk".into(),
                    Capabilities: Capabilities {
                        AbsoluteRange: 4095,
                        RelativeRange: 127,
                        CalibrationPending: true,
                        Buttons: 5,
                        Wheel: true,
                        KeyboardKeys: 6,
                        AsciiText: true,
                        UnicodeText: System,
                        SystemDesktop: System,
                        DesktopArea: if System {
                            Right
                        } else {
                            DesktopPart::default()
                        },
                        ..Default::default()
                    },
                    Parameters: vec![],
                }
                .WithMotion(),
            ]
        })
    }
}
impl PictureSource<(), Detail> for Desk {
    type Image = Picture;
    fn Sample<'a>(
        &'a self,
        _: Option<&'a ScreenComponent>,
        _: Detail,
    ) -> BoxFuture<'a, Result<VideoFrame<Picture>, Missing>> {
        Box::pin(async {
            let mut Image = RgbImage::from_pixel(400, 200, Rgb([20, 30, 40]));
            for (Left, Top, Side) in self.Blocks.lock().unwrap().iter() {
                for (X, Y) in (0..*Side).flat_map(|X| (0..*Side).map(move |Y| (X, Y))) {
                    Image.put_pixel(Left + X, Top + Y, Rgb([240, 230, 220]));
                }
            }
            let At = Pointed(&Sent(&self.Log));
            if self.Arrow.load(Ordering::Relaxed) && At.0 >= 0.0 {
                for (X, Y) in (0..6).flat_map(|Y| (0..=Y).map(move |X| (X, Y))) {
                    let (X, Y) = (At.0 as u32 + X, At.1 as u32 + Y);
                    if X < 400 && Y < 200 {
                        Image.put_pixel(X, Y, Rgb([250, 20, 20]));
                    }
                }
            }
            let mut Bytes = vec![];
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut Bytes, 90)
                .encode_image(&Image)
                .unwrap();
            use base64::{Engine, engine::general_purpose::STANDARD};
            let Jpeg = STANDARD.encode(Bytes);
            Ok(VideoFrame {
                Number: 3,
                Width: 1920,
                Height: 960,
                Rotation: 0,
                Audio: None,
                Picture: Picture {
                    Readable: Some(Jpeg.clone()),
                    GeometryId: uuid::Uuid::new_v4().to_string(),
                    Stable: true,
                    Changed: false,
                    Jpeg,
                },
            })
        })
    }
}
impl Channel for Desk {
    fn State<'a>(
        &'a self,
        _: &'a ScreenComponent,
    ) -> BoxFuture<'a, Result<ScreenInputState, Missing>> {
        Box::pin(async {
            Ok(ScreenInputState {
                State: ScreenAvailability::Ready,
                Indicators: vec![],
                Paused: None,
            })
        })
    }
    fn Connect<'a>(&'a self, _: &'a ScreenComponent) -> BoxFuture<'a, Result<Pipe, Missing>> {
        Box::pin(async {
            let Script = r#"while IFS= read -r line; do
                case "$line" in *Heartbeat*) ;; *) printf '%s\n' "$line" >> "$1" ;; esac
                case "$line" in *Send*) [ ! -e "$1.refuse" ] ;; esac && printf 'OK\n' || printf 'NO\n'
                case "$line" in *Close*) exit 0 ;; esac
            done"#;
            let mut Child = tokio::process::Command::new("sh")
                .args(["-c", Script, "helper"])
                .arg(&self.Log)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            Ok(Pipe {
                Writer: Child.stdin.take().unwrap(),
                Reader: Child.stdout.take().unwrap(),
                Child,
                Watchdog: ArmillaryHid::Reset,
                Reply: Duration::from_secs(1),
            })
        })
    }
}
struct Bench {
    Home: tempfile::TempDir,
    Node: Node,
    Desk: &'static Desk,
    /// Settings of the input. Clicks land exactly unless a test says otherwise.
    Settings: Value,
}
impl Bench {
    fn New() -> Self {
        let Home = tempfile::tempdir().unwrap();
        let Desk: &'static Desk = Box::leak(Box::new(Desk {
            Blocks: Lock::new(vec![(100, 50, 30)]),
            Log: Home.path().join("sent"),
            Arrow: AtomicBool::new(false),
            System: AtomicBool::new(false),
        }));
        let Node = Node {
            Drivers: Registry {
                Sources: vec![Desk],
                Inputs: vec![&ReadOnly, Desk],
                Extras: vec![],
            },
            Selections: Mutex::new(BTreeMap::new()),
            Observed: Mutex::new(BTreeMap::new()),
            Pointers: Mutex::new(BTreeMap::new()),
            Sounds: crate::Platform::Sound::Recorder::New(),
        };
        Self {
            Home,
            Node,
            Desk,
            Settings: json!({"ClickRadius":"0"}),
        }
    }
    async fn Call(&self, Name: &str, mut Arguments: Value) -> Result<Value, DeviceFault> {
        Arguments["Probe"] = json!({"Device":"peer","Registration":*Registration,
            "DeadlineMs":chrono::Utc::now().timestamp_millis()+5000});
        let Call = ToolCall {
            Id: Name.into(),
            Name: Name.into(),
            Arguments,
        };
        self.Node.Execute("peer", self.Home.path(), &Call).await
    }
    fn Screen() -> Value {
        json!({"TargetId":"screen-desk","BindingRevision":1,"Revision":1,"Name":"Desk",
            "Source":{"Driver":"Desk","Endpoint":"one","Settings":{}},
            "Input":{"Driver":"ReadOnly","Endpoint":"none","Settings":{}},"Extras":[]})
    }
    fn Input(&self) -> Value {
        json!({"Driver":"Desk","Endpoint":"one","Settings":self.Settings})
    }
    async fn Look(&self) -> Value {
        let Asked = json!({"Configuration":Self::Screen(),"Readable":true});
        self.Call("ScreenCapture", Asked).await.unwrap()["Frame"].clone()
    }
    /// A picture for a voice call, which no step refers to.
    async fn Show(&self) -> Value {
        let Asked = json!({"Configuration":Self::Screen(),"Readable":true,"Shown":true});
        self.Call("ScreenCapture", Asked).await.unwrap()["Frame"].clone()
    }
    /// The screen is the right half of the desktop.
    async fn Act(&self, Frame: &Value, Action: Value, Placed: bool) -> Result<Value, DeviceFault> {
        let Area = json!({"InputRevision":4,"MaximumError":0,"ErrorLimit":1,
            "Area":{"Left":500_000,"Top":0,"Width":500_000,"Height":1_000_000}});
        self.Step(Frame, Action, Placed.then_some(Area)).await
    }
    /// The screen is a monitor to the right of the one absolute positions span.
    async fn Reach(&self, Frame: &Value, Action: Value) -> Result<Value, DeviceFault> {
        let Walk = json!({"InputRevision":4,"MaximumError":0,"ErrorLimit":1,
            "Walk":{"Anchor":{"X":1_000_000,"Y":100_000},"Toward":"Right","Back":6,
                "Entry":{"X":772_500,"Y":100_000},"Coarse":{"X":37_500,"Y":75_000},
                "Fine":{"X":5_000,"Y":10_000}}});
        self.Step(Frame, Action, Some(Walk)).await
    }
    async fn Step(
        &self,
        Frame: &Value,
        Action: Value,
        Place: Option<Value>,
    ) -> Result<Value, DeviceFault> {
        let mut Request = json!({"Configuration":Self::Screen(),
            "Input":{"DeviceId":"desk","NodeId":"peer","Revision":4,"Input":self.Input()},
            "Step":{"Version":"1","TargetId":"screen-desk","ConnectionId":*Registration,
                "Generation":4,"Frame":Frame,"Action":Action}});
        if let Some(Place) = Place {
            Request["Placement"] = Place;
        }
        self.Call("ScreenOperation", Request).await
    }
    async fn Order(&self, Order: &str) -> Value {
        self.Call(
            "ScreenInputHandoff",
            json!({"Input":self.Input(),"Order":Order}),
        )
        .await
        .unwrap()
    }
    fn Sent(&self) -> Vec<Value> {
        Sent(&self.Desk.Log)
    }
}
fn Click() -> Value {
    json!({"Kind":"Click","Point":{"X":110,"Y":60},"Button":"Left"})
}

#[tokio::test]
async fn AClickLandsOnTheMeasuredPlaceAndSpendsItsObservation() {
    let Bench = Bench::New();
    let Seen = Bench.Look().await;
    assert_eq!(
        (&Seen["Width"], &Seen["Height"]),
        (&json!(400), &json!(200))
    );
    let Reply = Bench.Act(&Seen, Click(), true).await.unwrap();
    ValidateDocument("ScreenOperated", &Reply).unwrap();
    let Sent = Bench.Sent();
    // (0.5 + 110.5 / 400 / 2) * 4095 and 60.5 / 200 * 4095
    let At = json!({"X":2613,"Y":1239});
    assert_eq!(Sent[0]["Send"]["AbsolutePointer"]["Position"], At);
    assert_eq!(Sent[0]["Send"]["AbsolutePointer"]["Buttons"], 0);
    assert_eq!(Sent[1]["Send"]["AbsolutePointer"]["Position"], At);
    assert_eq!(Sent[1]["Send"]["AbsolutePointer"]["Buttons"], 1);
    assert_eq!(Sent[2..], [json!("Release"), json!("Close")]);

    let Again = Bench.Act(&Seen, Click(), true).await.unwrap_err();
    assert_eq!(Again.Code, "Phone.Stale");
    assert_eq!(Bench.Sent().len(), 4);
    // The picture that came back is what the next step refers to.
    let Next = Reply["Picture"]["Frame"].clone();
    assert!(Bench.Act(&Next, Click(), true).await.is_ok());
}
#[tokio::test]
async fn TheSystemTellsWhereItsScreensAreAndTakesAnyCharacter() {
    let Bench = Bench::New();
    Bench.Desk.System.store(true, Ordering::Relaxed);
    let Calibrated = json!({"Screens":[Bench::Screen()],
        "Input":{"DeviceId":"peer","NodeId":"peer","Revision":4,"Input":Bench.Input()}});
    let Found = Bench.Call("ScreenCalibration", Calibrated).await.unwrap();
    let Right = json!({"Left":500_000,"Top":0,"Width":500_000,"Height":1_000_000});
    assert_eq!(Found["Items"][0]["Placement"]["Area"], Right);
    assert!(Bench.Sent().is_empty(), "nothing moves for it");

    let Seen = Bench.Look().await;
    let Reply = Bench.Act(&Seen, Click(), false).await.unwrap();
    let At = json!({"X":2613,"Y":1239});
    assert_eq!(Bench.Sent()[0]["Send"]["AbsolutePointer"]["Position"], At);

    let Before = Bench.Sent().len();
    let Seen = Reply["Picture"]["Frame"].clone();
    let Text = json!({"Kind":"Type","Text":"琴a"});
    Bench.Act(&Seen, Text, false).await.unwrap();
    let Typed: Vec<_> = Bench.Sent()[Before..]
        .iter()
        .filter_map(|Report| Report["Send"].get("Character").cloned())
        .collect();
    assert_eq!(Typed, [json!("琴"), json!("a")]);
}
#[tokio::test]
async fn AStepTheSystemRefusesIsToldAndTheNextOneGoesOn() {
    let Bench = Bench::New();
    Bench.Desk.System.store(true, Ordering::Relaxed);
    let Mark = Bench.Home.path().join("sent.refuse");
    std::fs::write(&Mark, "").unwrap();
    let Seen = Bench.Look().await;
    let Refused = Bench.Act(&Seen, Click(), false).await.unwrap_err();
    assert_eq!(Refused.Message, "Screen unavailable: Protected");
    assert_eq!(Refused.Unknown, None);
    std::fs::remove_file(Mark).unwrap();
    let Seen = Bench.Look().await;
    Bench.Act(&Seen, Click(), false).await.unwrap();
}
#[tokio::test]
async fn NothingIsSentWhenTheTargetChangedOrTheStepCannotBeDone() {
    let Bench = Bench::New();
    let Seen = Bench.Look().await;
    // Far from the target a change does not matter.
    Bench.Desk.Blocks.lock().unwrap().push((300, 120, 60));
    let Reply = Bench.Act(&Seen, Click(), true).await.unwrap();
    let Before = Bench.Sent().len();
    Bench.Desk.Blocks.lock().unwrap().push((90, 30, 80));
    let Seen = Reply["Picture"]["Frame"].clone();
    let Covered = Bench.Act(&Seen, Click(), true).await.unwrap_err();
    assert_eq!(Covered.Code, "Phone.Stale");

    let Touch = json!({"Kind":"Touch","Contacts":[{"Start":{"X":1,"Y":1}}],"DurationMs":50});
    for (Action, Placed, Cause) in [
        (Click(), false, "Calibration"),
        (Touch, true, "Touch"),
        (json!({"Kind":"Type","Text":"字"}), true, "InputMethod"),
        (
            json!({"Kind":"Key","Name":"Ctrl+Nothing"}),
            true,
            "Keyboard",
        ),
    ] {
        let Seen = Bench.Look().await;
        let Refused = Bench.Act(&Seen, Action, Placed).await.unwrap_err();
        assert_eq!(Refused.Message, format!("Screen unavailable: {Cause}"));
        assert_eq!(Refused.Unknown, None);
    }
    assert_eq!(Bench.Sent().len(), Before);
    // The keyboard needs no measured place.
    let Seen = Bench.Look().await;
    let Keys = json!({"Kind":"Key","Name":"Ctrl+S"});
    // A picture shown to a voice call meanwhile takes nothing from the step.
    Bench.Show().await;
    Bench.Act(&Seen, Keys, false).await.unwrap();
    assert_eq!(Bench.Sent()[Before]["Send"]["Keyboard"]["Modifiers"], 1);
}
#[tokio::test]
async fn APauseReleasesTheStepUnderWayAndHoldsBackTheNext() {
    let Bench = Bench::New();
    let Seen = Bench.Look().await;
    let Drag = json!({"Kind":"Drag","Point":{"X":10,"Y":10},"End":{"X":200,"Y":150},
        "Button":"Left","DurationMs":4000});
    let Started = std::time::Instant::now();
    let (Ended, Paused) = tokio::join!(Bench.Act(&Seen, Drag, true), async {
        while Bench.Sent().len() < 3 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        Bench.Order("Pause").await
    });
    assert!(Started.elapsed() < Duration::from_secs(3));
    assert_eq!(Paused["Paused"], true);
    // Part of the drag arrived. Only a person can tell what it did.
    assert_eq!(Ended.unwrap_err().Unknown, Some(true));
    assert_eq!(Bench.Sent().last(), Some(&json!("Close")));
    let Count = Bench.Sent().len();

    let Seen = Bench.Look().await;
    let Held = Bench.Act(&Seen, Click(), true).await.unwrap_err();
    assert_eq!(Held.Code, "Phone.Protected");
    assert_eq!(Bench.Sent().len(), Count);

    assert_eq!(Bench.Order("Resume").await["Paused"], false);
    let Seen = Bench.Look().await;
    assert!(Bench.Act(&Seen, Click(), true).await.is_ok());
}
#[tokio::test]
async fn AScreenBesideThePrimaryIsWalkedToAndCheckedBeforeThePress() {
    let Bench = Bench::New();
    let Pressed = |Sent: &[Value]| {
        let Held = |Report: &Value| Report["Send"]["Pointer"]["Buttons"] == 1;
        Sent.iter().position(Held)
    };
    // The pointer does not show up where it was sent, so nothing is pressed.
    let Seen = Bench.Look().await;
    let Unseen = Bench.Reach(&Seen, Click()).await.unwrap_err();
    assert_eq!(Unseen.Message, "Screen unavailable: PositionFeedback");
    assert_eq!(Unseen.Unknown, None);
    assert_eq!(Pressed(&Bench.Sent()), None);

    Bench.Desk.Arrow.store(true, Ordering::Relaxed);
    let mut Seen = Bench.Look().await;
    // The second click finds the pointer where the first one left it.
    for _ in 0..2 {
        let Before = Bench.Sent().len();
        let Reply = Bench.Reach(&Seen, Click()).await.unwrap();
        let Sent = Bench.Sent();
        let Press = Before + Pressed(&Sent[Before..]).unwrap();
        let At = Pointed(&Sent[..Press]);
        assert!((At.0 - 110.5).hypot(At.1 - 60.5) < 2.5, "{At:?}");
        assert_eq!(Sent[Press + 1..], [json!("Release"), json!("Close")]);
        Seen = Reply["Picture"]["Frame"].clone();
    }
    let Before = Bench.Sent().len();
    let Drag = json!({"Kind":"Drag","Point":{"X":30,"Y":20},"End":{"X":300,"Y":150},
        "Button":"Left","DurationMs":400});
    Bench.Reach(&Seen, Drag).await.unwrap();
    let Sent = Bench.Sent();
    let First = Before + Pressed(&Sent[Before..]).unwrap();
    let Start = Pointed(&Sent[..First]);
    assert!((Start.0 - 30.5).hypot(Start.1 - 20.5) < 2.5, "{Start:?}");
    let End = Pointed(&Sent);
    assert!((End.0 - 300.5).hypot(End.1 - 150.5) < 2.5, "{End:?}");
    let Held = |Report: &Value| Report["Send"]["Pointer"]["Buttons"] == 1;
    assert!(Sent[First..Sent.len() - 2].iter().all(Held));
    // It goes as it was measured: across, down, then the same two in small.
    let Shift = |Report: &Value| {
        let Pointer = &Report["Send"]["Pointer"];
        Some((Pointer["X"].as_i64()?, Pointer["Y"].as_i64()?))
    };
    let mut Legs: Vec<_> = Sent[First..].iter().filter_map(Shift).collect();
    Legs.retain(|Leg| *Leg != (0, 0));
    Legs.dedup();
    assert!((2..=4).contains(&Legs.len()), "{Legs:?}");
}
/// Places of the absolute pointer with the buttons held there, step by step.
fn Places(Sent: &[Value]) -> Vec<(f64, f64, u64)> {
    Sent.iter()
        .filter_map(|Report| {
            let Report = Report["Send"].get("AbsolutePointer")?;
            let Number = |Value: &Value| Value.as_f64().unwrap();
            let Place = &Report["Position"];
            Some((
                Number(&Place["X"]),
                Number(&Place["Y"]),
                Report["Buttons"].as_u64().unwrap(),
            ))
        })
        .collect()
}
#[tokio::test]
async fn TheMouseTravelsToItsTargetAndLandsALittleBesideIt() {
    let mut Bench = Bench::New();
    Bench.Settings = json!({"Speed":"Fast"});
    let Target = (2612.9, 1238.7);
    let (Across, Down) = (4095.0 / 800.0, 4095.0 / 200.0);
    let mut Landed = std::collections::BTreeSet::new();
    let mut Seen = Bench.Look().await;
    for Round in 0..6 {
        let Before = Bench.Sent().len();
        let Reply = Bench.Act(&Seen, Click(), true).await.unwrap();
        Seen = Reply["Picture"]["Frame"].clone();
        let Way = Places(&Bench.Sent()[Before..]);
        let (X, Y, Buttons) = *Way.last().unwrap();
        assert_eq!(Buttons, 1);
        // Offsets are in pixels of the picture, at most three of them.
        let Away = ((X - Target.0) / Across).hypot((Y - Target.1) / Down);
        assert!(Away < 3.2, "{Round}: {Away}");
        Landed.insert((X as u64, Y as u64));
        // It is at rest on the place it presses.
        assert_eq!(Way[Way.len() - 2], (X, Y, 0));
    }
    assert!(Landed.len() > 1, "{Landed:?}");

    let Before = Bench.Sent().len();
    let Far = json!({"Kind":"Move","Point":{"X":390,"Y":190}});
    let Started = std::time::Instant::now();
    let Reply = Bench.Act(&Seen, Far, true).await.unwrap();
    assert!(Started.elapsed() > Duration::from_millis(160));
    let Way = Places(&Bench.Sent()[Before..]);
    assert!(Way.len() >= 16, "{}", Way.len());
    assert!(Way.windows(2).all(|W| W[0].0 <= W[1].0 && W[0].1 <= W[1].1));
    // Slow at both ends, fast between them.
    let Step = |At: usize| Way[At].0 - Way[At - 1].0;
    assert!(Step(Way.len() / 2) > 2.0 * Step(1).max(Step(Way.len() - 1)));

    // The chosen course applies to this way as well.
    Bench.Settings = json!({"Trajectory":"Absolute"});
    let Before = Bench.Sent().len();
    let Seen = Reply["Picture"]["Frame"].clone();
    Bench.Act(&Seen, Click(), true).await.unwrap();
    assert_eq!(Places(&Bench.Sent()[Before..]).len(), 2);
}
