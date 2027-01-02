//! Device screen operations travel on the paired worker, never on a separate listener.
use super::{
    Capabilities, Discovery, Equipment, Helper::Pipe, Missing, Offer, Operation, PictureSource,
    Placement, Registry,
};
use crate::Interaction::{self, Barrier, Handoff, Permit};
use ArmillaryProtocol::{
    DeviceFault, ScreenAvailability, ScreenCalibration, ScreenCapture, ScreenClipboard,
    ScreenComponent, ScreenConfiguration, ScreenCopied, ScreenFrame, ScreenHeard, ScreenInputCheck,
    ScreenInputHandoff, ScreenInputOrder, ScreenInputState, ScreenOperated, ScreenOperation,
    ScreenPicture, ScreenPlacement, ScreenPlacementRecord, ScreenPlacements, ScreenProbe,
    ScreenRole, ScreenSound, ScreenSpace, ToolCall, ValidateDocument,
};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::Duration,
};
use tokio::sync::Mutex;

pub(crate) static Registration: LazyLock<String> =
    LazyLock::new(|| uuid::Uuid::new_v4().to_string());
type Source = dyn PictureSource<(), Detail, Image = Picture>;
/// What a picture is for. Watching stays small and quick.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Detail {
    Preview,
    Readable,
}
type Drivers = Registry<&'static Source, &'static dyn Channel, &'static dyn Discovery<()>>;
#[derive(Clone)]
pub(crate) struct Picture {
    /// The same picture in the size a model can read text from, when asked for.
    pub Readable: Option<String>,
    pub GeometryId: String,
    pub Stable: bool,
    pub Changed: bool,
    pub Jpeg: String,
}
/// A computer's keyboard and mouse. Only the selected one is ever opened.
pub(crate) trait Channel: Discovery<()> {
    fn State<'a>(
        &'a self,
        _Choice: &'a ScreenComponent,
    ) -> BoxFuture<'a, Result<ScreenInputState, Missing>> {
        Box::pin(async { Err(Missing::Input) })
    }
    fn Pointer<'a>(
        &'a self,
        _Choice: &'a ScreenComponent,
    ) -> BoxFuture<'a, Result<Box<dyn Pointer>, Missing>> {
        Box::pin(async { Err(Missing::Pointer) })
    }
    /// Opens the receiver for one step. The caller owns it until it is closed.
    fn Connect<'a>(&'a self, _Choice: &'a ScreenComponent) -> BoxFuture<'a, Result<Pipe, Missing>> {
        Box::pin(async { Err(Missing::Input) })
    }
}
/// A pointer held for one measurement. It moves and never presses a button.
/// Dropping it has the helper release the receiver by itself.
pub(crate) trait Pointer: Send {
    /// The largest coordinate. The whole desktop lies between zero and it.
    fn Range(&self) -> u32;
    fn Move(&mut self, X: u32, Y: u32) -> BoxFuture<'_, Result<(), Missing>>;
    /// Moves from where the pointer stands.
    fn Shift(&mut self, _X: i16, _Y: i16) -> BoxFuture<'_, Result<(), Missing>> {
        Box::pin(async { Err(Missing::Pointer) })
    }
    fn Close(self: Box<Self>) -> BoxFuture<'static, Result<(), Missing>>;
}
struct ReadOnly;
impl Channel for ReadOnly {}
impl Discovery<()> for ReadOnly {
    fn Id(&self) -> &'static str {
        "ReadOnly"
    }
    fn Discover<'a>(&'a self, _: &'a ()) -> BoxFuture<'a, Vec<Offer>> {
        Box::pin(async {
            vec![Offer {
                Endpoint: "none".into(),
                Title: "Read only".into(),
                Capabilities: Capabilities::default(),
                Parameters: vec![],
            }]
        })
    }
}
struct Node {
    Drivers: Drivers,
    Selections: Mutex<BTreeMap<String, (ScreenConfiguration, &'static Source)>>,
    /// The last readable picture of each screen: what a step refers to.
    Observed: Mutex<BTreeMap<String, Operation::Observed>>,
    /// Where the last step left the absolute pointer of each input.
    Pointers: Mutex<BTreeMap<PathBuf, ArmillaryHid::Contact>>,
    Sounds: crate::Platform::Sound::Recorder,
}
static Device: LazyLock<Node> = LazyLock::new(|| Node {
    Drivers: Registry {
        Sources: vec![
            #[cfg(any(target_os = "linux", windows))]
            &crate::Platform::Video::Source,
            #[cfg(any(target_os = "linux", target_os = "macos", windows))]
            &crate::Platform::Video::Screens,
        ],
        Inputs: vec![
            &ReadOnly,
            #[cfg(target_os = "linux")]
            &crate::Platform::Serial::Module,
            #[cfg(any(target_os = "linux", target_os = "macos", windows))]
            &crate::Platform::SystemInput::System,
        ],
        Extras: vec![],
    },
    Selections: Mutex::new(BTreeMap::new()),
    Observed: Mutex::new(BTreeMap::new()),
    Pointers: Mutex::new(BTreeMap::new()),
    Sounds: crate::Platform::Sound::Recorder::New(),
});
pub(crate) fn Available() -> Option<String> {
    (!Device.Drivers.Sources.is_empty()).then(|| Registration.clone())
}
fn Invalid() -> DeviceFault {
    crate::Project::FolderWorkspace::Fault("Phone.Denied", "Invalid screen request")
}
fn Stale() -> DeviceFault {
    crate::Project::FolderWorkspace::Fault("Phone.Stale", "Screen request expired or was replaced")
}
// The category names a capability. Device paths and system errors stay local.
fn Unavailable(Cause: Missing) -> DeviceFault {
    crate::Project::FolderWorkspace::Fault(
        "Phone.Offline",
        format!("Screen unavailable: {Cause:?}"),
    )
}
/// Home is the node's state directory, where its emergency stop is recorded.
pub(crate) async fn Execute(
    DeviceId: &str,
    Home: &Path,
    Call: &ToolCall,
) -> Result<Value, DeviceFault> {
    Device.Execute(DeviceId, Home, Call).await
}
/// One input module is one domain: a pause or a stop holds back all its input.
fn Base(Home: &Path, Input: &ScreenComponent) -> PathBuf {
    Home.join(format!("input-{}-{}", Input.Driver, Input.Endpoint))
}
fn Read<T: serde::de::DeserializeOwned>(Name: &str, Call: &ToolCall) -> Result<T, DeviceFault> {
    ValidateDocument(Name, &Call.Arguments).map_err(|_| Invalid())?;
    serde_json::from_value(Call.Arguments.clone()).map_err(|_| Invalid())
}
fn Current(Probe: &ScreenProbe, DeviceId: &str) -> Result<(), DeviceFault> {
    if Probe.Device != DeviceId
        || Probe.Registration != *Registration
        || Probe.DeadlineMs <= chrono::Utc::now().timestamp_millis() as u64
    {
        return Err(Stale());
    }
    Ok(())
}
fn Held(Cause: Barrier) -> DeviceFault {
    let (Code, Message) = match Cause {
        Barrier::Busy => ("Phone.Busy", "Input is in use"),
        Barrier::Stale => return Stale(),
        _ => ("Phone.Protected", "Input is paused"),
    };
    crate::Project::FolderWorkspace::Fault(Code, Message)
}
/// Some input may have reached the computer. Nobody may send it again.
fn Unconfirmed(Cause: Missing) -> DeviceFault {
    DeviceFault {
        Unknown: Some(true),
        ..Unavailable(Cause)
    }
}
/// How long one step or one calibration may hold an input module.
const Hold: Duration = Duration::from_secs(60);
/// Time for a click or a key to show its first effect.
const Effect: Duration = Duration::from_millis(350);
/// Time for a move to reach the computer, be drawn and come back.
const Settle: Duration = Duration::from_millis(220);
fn Record(Screen: &ScreenConfiguration, Placement: ScreenPlacement) -> ScreenPlacementRecord {
    ScreenPlacementRecord {
        TargetId: Screen.TargetId.clone(),
        Revision: Screen.Revision,
        Placement,
    }
}
struct Captured<'a>(&'static Source, &'a ScreenConfiguration);
impl Placement::View for Captured<'_> {
    fn Read(&self) -> BoxFuture<'_, Result<(Picture, u32), Missing>> {
        Box::pin(async move {
            let Frame = self.0.Sample(Some(&self.1.Source), Detail::Preview).await?;
            Ok((Frame.Picture, Frame.Width))
        })
    }
}
impl Node {
    /// The channel driver of an input this node offers now.
    async fn Input(&self, Choice: &ScreenComponent) -> Result<&'static dyn Channel, DeviceFault> {
        let Catalog = self.Drivers.Scan(&()).await.map_err(Unavailable)?.Catalog;
        ArmillaryKernel::Screen::ValidateComponent(&Catalog, ScreenRole::Input, Choice)
            .map_err(|_| Unavailable(Missing::Input))?;
        self.Drivers
            .Inputs
            .iter()
            .find(|Driver| Driver.Id() == Choice.Driver)
            .copied()
            .ok_or_else(|| Unavailable(Missing::Input))
    }
    async fn Calibrate(
        &self,
        Home: &Path,
        Request: &ScreenCalibration,
    ) -> Result<ScreenPlacements, DeviceFault> {
        let Input = &Request.Input;
        let Channel = self.Input(&Input.Input).await?;
        let Catalog = self.Drivers.Scan(&()).await.map_err(Unavailable)?.Catalog;
        let (mut Items, mut Rest) = (vec![], vec![]);
        for Screen in &Request.Screens {
            match Equipment::Locate(&Catalog, Screen, Input).map_err(Unavailable)? {
                Some(Placement) => Items.push(Record(Screen, Placement)),
                None => Rest.push(Screen),
            }
        }
        // What the system tells is not measured, and the pointer stays.
        if Rest.is_empty() {
            return Ok(ScreenPlacements { Items });
        }
        let Screens = Rest
            .iter()
            .copied()
            .map(|Choice| {
                let Parts = self.Drivers.Compose::<()>(&Catalog, Choice)?;
                Ok(Captured(*Parts.Source, Choice))
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(Unavailable)?;
        let Views: Vec<&dyn Placement::View> = Screens
            .iter()
            .map(|Screen| Screen as &dyn Placement::View)
            .collect();
        // Opening a source takes longer than the pointer may be left alone.
        for View in &Views {
            View.Read().await.map_err(Unavailable)?;
        }
        let Base = Base(Home, &Input.Input);
        let Permit = Permit::Acquire(&Base, Hold).map_err(Held)?;
        self.Pointers.lock().await.remove(&Base);
        let Ownership = super::Ownership::Retain(&Permit, &Base).map_err(Unavailable)?;
        let mut Mouse = Channel.Pointer(&Input.Input).await.map_err(Unavailable)?;
        let Found = tokio::select! {
            biased;
            () = Ownership.Stopped() => Err(Missing::Input),
            Found = Placement::Measure(&mut *Mouse, &Views, Input.Revision, Settle) => Found,
        };
        Mouse.Close().await.map_err(Unavailable)?;
        let Found = Found.map_err(Unavailable)?.into_iter().zip(Rest);
        Items.extend(Found.filter_map(|(Placement, Screen)| Some(Record(Screen, Placement?))));
        Ok(ScreenPlacements { Items })
    }
    async fn State(
        &self,
        Home: &Path,
        Input: &ScreenComponent,
    ) -> Result<ScreenInputState, DeviceFault> {
        let Channel = self.Input(Input).await?;
        let Base = Base(Home, Input);
        let mut State = match Channel.State(Input).await {
            // The module answers only its owner while a step is under way.
            Err(_) if Interaction::Lock(&Base, "lock").is_err() => ScreenInputState {
                State: ScreenAvailability::Ready,
                Indicators: vec![],
                Paused: None,
            },
            Read => Read.map_err(Unavailable)?,
        };
        State.Paused = Some(Interaction::Interrupted(&Base));
        Ok(State)
    }
    async fn HandOver(
        &self,
        Home: &Path,
        Request: &ScreenInputHandoff,
    ) -> Result<ScreenInputState, DeviceFault> {
        let Base = Base(Home, &Request.Input);
        let Action = match Request.Order {
            ScreenInputOrder::Pause => Handoff::Pause,
            ScreenInputOrder::Resume => Handoff::Return,
        };
        if Action == Handoff::Pause || Interaction::Interrupted(&Base) {
            Interaction::ChangeLocked::<Barrier, _>(&Base, Action, None, || async { Ok(()) })
                .await
                .map_err(Held)?;
        }
        self.State(Home, &Request.Input).await
    }
    /// A readable picture, kept as what the next step on this screen refers to.
    async fn Observe(
        &self,
        Source: &Source,
        Choice: &ScreenConfiguration,
    ) -> Result<ScreenPicture, Missing> {
        let (Picture, Image) = Inspect(Source, Choice).await?;
        let Seen = Operation::Observed {
            Id: Picture.Frame.ObservationId.clone(),
            Revision: Choice.Revision,
            Image,
        };
        let mut Observed = self.Observed.lock().await;
        if Observed.len() >= 64 {
            Observed.clear();
        }
        Observed.insert(Choice.TargetId.clone(), Seen);
        Ok(Picture)
    }
    async fn Operate(
        &self,
        DeviceId: &str,
        Home: &Path,
        Request: &ScreenOperation,
    ) -> Result<ScreenOperated, DeviceFault> {
        let (Step, Choice) = (&Request.Step, &Request.Configuration);
        let Input = &Request.Input;
        // A step spends the observation it names, even when it is refused.
        // An old reference leaves the latest one alone.
        let Seen = {
            let mut Observed = self.Observed.lock().await;
            if Observed
                .get(&Choice.TargetId)
                .is_none_or(|Seen| Seen.Id != Step.Frame.ObservationId)
            {
                return Err(Stale());
            }
            Observed
                .remove(&Choice.TargetId)
                .filter(|Seen| {
                    Seen.Revision == Choice.Revision
                        && Step.Frame.Width == u64::from(Seen.Image.width())
                        && Step.Frame.Height == u64::from(Seen.Image.height())
                })
                .ok_or_else(Stale)?
        };
        if Step.TargetId != Choice.TargetId
            || Step.ConnectionId != *Registration
            || Step.Generation != Input.Revision
            || Request
                .Placement
                .as_ref()
                .is_some_and(|Place| Place.InputRevision != Input.Revision)
        {
            return Err(Stale());
        }
        let Channel = self.Input(&Input.Input).await?;
        let Catalog = self.Drivers.Scan(&()).await.map_err(Unavailable)?.Catalog;
        let Source = *self
            .Drivers
            .Compose::<()>(&Catalog, Choice)
            .map_err(Unavailable)?
            .Source;
        let Whole = ScreenConfiguration {
            Input: Input.Input.clone(),
            ..Choice.clone()
        };
        let Gear = Equipment::Select(&Catalog, &Whole).map_err(Unavailable)?;
        let Base = Base(Home, &Input.Input);
        let From = self.Pointers.lock().await.get(&Base).copied();
        let Ready = Operation::Prepare(Request, &Gear, From).map_err(Unavailable)?;
        let Permit = Permit::Acquire(&Base, Hold).map_err(Held)?;
        let Look = |After: Duration| -> BoxFuture<'_, Result<_, Missing>> {
            Box::pin(async move {
                tokio::time::sleep(After).await;
                let Now = Source
                    .Sample(Some(&Choice.Source), Detail::Readable)
                    .await?;
                Operation::Decode(&Now.Picture.Readable.ok_or(Missing::Source)?)
            })
        };
        let Now = Look(Duration::ZERO).await.map_err(Unavailable)?;
        if !Seen.Holds(&Now, &Step.Action) {
            return Err(Stale());
        }
        let Pipe = Channel.Connect(&Input.Input).await.map_err(Unavailable)?;
        // Nothing has been sent yet. From here on a failure leaves doubt.
        if let Err(Late) = Current(&Request.Probe, DeviceId) {
            Pipe.Close().await.map_err(Unavailable)?;
            return Err(Late);
        }
        let Sent = Operation::Send(&Ready, Pipe, &Permit, &Base, &Now, &|| Look(Settle)).await;
        {
            let mut Pointers = self.Pointers.lock().await;
            match (&Sent, Ready.End) {
                (Ok(_), Some(End)) => drop(Pointers.insert(Base, End)),
                (Ok(_), None) if !Ready.Walks() => {}
                _ => drop(Pointers.remove(&Base)),
            }
        }
        let Sent = Sent.map_err(|Cause| match Cause {
            // The input met something that takes none, and ended there.
            Missing::Protected => Unavailable(Cause),
            _ => Unconfirmed(Cause),
        });
        if !Sent? {
            return Err(Unavailable(Missing::PositionFeedback));
        }
        tokio::time::sleep(Effect).await;
        Ok(ScreenOperated {
            Delivered: true,
            Picture: self.Observe(Source, Choice).await.ok(),
        })
    }
    async fn Execute(
        &self,
        DeviceId: &str,
        Home: &Path,
        Call: &ToolCall,
    ) -> Result<Value, DeviceFault> {
        let (Probe, Request) = match Call.Name.as_str() {
            "ScreenInventory" => (Read::<ScreenProbe>("ScreenProbe", Call)?, None),
            "ScreenCapture" => {
                let Request: ScreenCapture = Read("ScreenCapture", Call)?;
                let Readable = Request.Readable == Some(true);
                let Aim = match (Readable, Request.Shown == Some(true)) {
                    (true, false) => Aim::Read,
                    (true, true) => Aim::Show,
                    (false, _) => Aim::Watch,
                };
                (Request.Probe, Some((Request.Configuration, Aim)))
            }
            "ScreenSound" => {
                let Request: ScreenSound = Read("ScreenSound", Call)?;
                let Aim = Aim::Hear(Request.Seconds, Request.Recording);
                (Request.Probe, Some((Request.Configuration, Aim)))
            }
            "ScreenInputCheck" => {
                let Request: ScreenInputCheck = Read("ScreenInputCheck", Call)?;
                Current(&Request.Probe, DeviceId)?;
                return Ok(json!(self.State(Home, &Request.Input).await?));
            }
            "ScreenInputHandoff" => {
                let Request: ScreenInputHandoff = Read("ScreenInputHandoff", Call)?;
                Current(&Request.Probe, DeviceId)?;
                return Ok(json!(self.HandOver(Home, &Request).await?));
            }
            "ScreenClipboard" => {
                let Request: ScreenClipboard = Read("ScreenClipboard", Call)?;
                Current(&Request.Probe, DeviceId)?;
                use crate::Platform::Clipboard;
                if Request.WhenComposing == Some(true) && !Clipboard::Composes().await {
                    return Ok(json!(ScreenCopied { Paste: None }));
                }
                Clipboard::Copy(&Request.Text)
                    .await
                    .map_err(|_| Unavailable(Missing::Clipboard))?;
                return Ok(json!(ScreenCopied {
                    Paste: Some(Clipboard::Paste.into()),
                }));
            }
            "ScreenOperation" => {
                let Request: ScreenOperation = Read("ScreenOperation", Call)?;
                Current(&Request.Probe, DeviceId)?;
                return Ok(json!(self.Operate(DeviceId, Home, &Request).await?));
            }
            "ScreenCalibration" => {
                let Request: ScreenCalibration = Read("ScreenCalibration", Call)?;
                Current(&Request.Probe, DeviceId)?;
                return Ok(json!(self.Calibrate(Home, &Request).await?));
            }
            _ => return Err(Invalid()),
        };
        Current(&Probe, DeviceId)?;
        let Some((Choice, Aim)) = Request else {
            let Listing = self.Drivers.Scan(&()).await.map_err(Unavailable)?;
            return Ok(json!(Listing.Catalog));
        };
        if Choice.Revision == 0 {
            return Err(Invalid());
        }
        let mut Selections = self.Selections.lock().await;
        if Selections
            .get(&Choice.TargetId)
            .is_none_or(|(Prior, _)| Prior != &Choice)
        {
            if Selections
                .get(&Choice.TargetId)
                .is_some_and(|(Prior, _)| Prior.Revision >= Choice.Revision)
            {
                return Err(Stale());
            }
            let Catalog = self.Drivers.Scan(&()).await.map_err(Unavailable)?.Catalog;
            let Source = *self
                .Drivers
                .Compose::<()>(&Catalog, &Choice)
                .map_err(Unavailable)?
                .Source;
            // Only the current selection for each physical source needs to be kept.
            Selections.retain(|_, (Prior, _)| {
                Prior.Source.Driver != Choice.Source.Driver
                    || Prior.Source.Endpoint != Choice.Source.Endpoint
            });
            if Selections.len() >= 1024 {
                return Err(Unavailable(Missing::Source));
            }
            Selections.insert(Choice.TargetId.clone(), (Choice.clone(), Source));
        }
        let Source = Selections.get(&Choice.TargetId).ok_or_else(Stale)?.1;
        drop(Selections);
        let Taken = match Aim {
            Aim::Read => self.Observe(Source, &Choice).await.map(|Seen| json!(Seen)),
            Aim::Show => Inspect(Source, &Choice).await.map(|(Seen, _)| json!(Seen)),
            Aim::Watch => Glance(Source, &Choice).await.map(|Seen| json!(Seen)),
            Aim::Hear(Seconds, Recording) => self
                .Hear(Source, &Choice, Seconds, Recording)
                .await
                .map(|Heard| json!(Heard)),
        }
        .map_err(Unavailable)?;
        let Selected = self.Selections.lock().await;
        Current(&Probe, DeviceId)?;
        if Selected
            .get(&Choice.TargetId)
            .is_none_or(|(Latest, _)| *Latest != Choice)
        {
            return Err(Stale());
        }
        Ok(Taken)
    }
    async fn Hear(
        &self,
        Source: &Source,
        Choice: &ScreenConfiguration,
        Seconds: u64,
        Recording: Option<String>,
    ) -> Result<ScreenHeard, Missing> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let Key = format!("{}/{}", Choice.Source.Driver, Choice.Source.Endpoint);
        let Recording = match Recording {
            Some(Recording) => Recording,
            None => {
                let Programs = Source.Sound(&Choice.Source).await?;
                self.Sounds.Begin(&Key, Programs).await?
            }
        };
        let Bytes = Seconds as usize * crate::Platform::Sound::Second;
        let Pcm = self.Sounds.Next(&Key, &Recording, Bytes).await?;
        Ok(ScreenHeard {
            Recording,
            Pcm: STANDARD.encode(Pcm),
        })
    }
}
/// What one request wants of a source.
enum Aim {
    Watch,
    /// A readable picture that no step refers to.
    Show,
    Read,
    /// So many seconds, of a recording under way unless it is new.
    Hear(u64, Option<String>),
}
/// A picture a model can read text from, and its pixels.
async fn Inspect(
    Source: &Source,
    Choice: &ScreenConfiguration,
) -> Result<(ScreenPicture, image::RgbImage), Missing> {
    let Sample = Source
        .Sample(Some(&Choice.Source), Detail::Readable)
        .await?;
    let Jpeg = Sample.Picture.Readable.ok_or(Missing::Source)?;
    let Image = Operation::Decode(&Jpeg)?;
    let Picture = ScreenPicture {
        Frame: ScreenFrame {
            ObservationId: uuid::Uuid::new_v4().to_string(),
            Space: ScreenSpace::FramePixels,
            Number: Sample.Number,
            Width: Image.width().into(),
            Height: Image.height().into(),
        },
        GeometryId: Sample.Picture.GeometryId,
        Stable: Sample.Picture.Stable,
        Changed: Sample.Picture.Changed,
        Jpeg,
    };
    Ok((Picture, Image))
}
/// A picture to watch. No step can refer to it.
async fn Glance(Source: &Source, Choice: &ScreenConfiguration) -> Result<ScreenPicture, Missing> {
    let Sample = Source.Sample(Some(&Choice.Source), Detail::Preview).await?;
    let Picture = Sample.Picture;
    Ok(ScreenPicture {
        Frame: ScreenFrame {
            ObservationId: uuid::Uuid::new_v4().to_string(),
            Space: ScreenSpace::FramePixels,
            Number: Sample.Number,
            Width: Sample.Width.into(),
            Height: Sample.Height.into(),
        },
        GeometryId: Picture.GeometryId,
        Stable: Picture.Stable,
        Changed: Picture.Changed,
        Jpeg: Picture.Jpeg,
    })
}

#[cfg(all(test, unix))]
mod Steps;
#[cfg(test)]
mod Tests {
    use super::super::VideoFrame;
    use super::*;

    struct Canvas;
    impl Discovery<()> for Canvas {
        fn Id(&self) -> &'static str {
            "Canvas"
        }
        fn Discover<'a>(&'a self, _: &'a ()) -> BoxFuture<'a, Vec<Offer>> {
            Box::pin(async {
                ["left", "right"]
                    .map(|Endpoint| Offer {
                        Endpoint: Endpoint.into(),
                        Title: "Canvas".into(),
                        Capabilities: Capabilities::default(),
                        Parameters: vec![],
                    })
                    .into()
            })
        }
    }
    impl PictureSource<(), Detail> for Canvas {
        type Image = Picture;
        fn Sample<'a>(
            &'a self,
            Choice: Option<&'a ScreenComponent>,
            _: Detail,
        ) -> BoxFuture<'a, Result<VideoFrame<Picture>, Missing>> {
            Box::pin(async move {
                let Number = match Choice.ok_or(Missing::Source)?.Endpoint.as_str() {
                    "left" => 7,
                    "right" => 9,
                    _ => return Err(Missing::Source),
                };
                Ok(VideoFrame {
                    Number,
                    Width: 123,
                    Height: 456,
                    Rotation: 0,
                    Audio: None,
                    Picture: Picture {
                        Readable: None,
                        GeometryId: uuid::Uuid::new_v4().to_string(),
                        Stable: false,
                        Changed: true,
                        Jpeg: "/9j/2Q==".into(),
                    },
                })
            })
        }
        fn Sound<'a>(
            &'a self,
            Choice: &'a ScreenComponent,
        ) -> BoxFuture<'a, Result<Vec<tokio::process::Command>, Missing>> {
            Box::pin(async move {
                if Choice.Endpoint != "left" {
                    return Err(Missing::Sound);
                }
                let mut Program = tokio::process::Command::new("cat");
                Program.arg("/dev/zero");
                Ok(vec![Program])
            })
        }
    }
    #[tokio::test]
    async fn TwoSourcesUseIndependentConfigurationsAndRejectExpiredOrForeignProbes() {
        let Home = tempfile::tempdir().unwrap();
        let Node = Node {
            Drivers: Registry {
                Sources: vec![&Canvas],
                Inputs: vec![&ReadOnly],
                Extras: vec![],
            },
            Selections: Mutex::new(BTreeMap::new()),
            Observed: Mutex::new(BTreeMap::new()),
            Pointers: Mutex::new(BTreeMap::new()),
            Sounds: crate::Platform::Sound::Recorder::New(),
        };
        let Probe = json!({"Device":"peer","Registration":*Registration,"DeadlineMs":chrono::Utc::now().timestamp_millis()+5000});
        let Inventory = ToolCall {
            Id: "scan".into(),
            Name: "ScreenInventory".into(),
            Arguments: Probe.clone(),
        };
        let Catalog = Node.Execute("peer", Home.path(), &Inventory).await.unwrap();
        ValidateDocument("ScreenCatalog", &Catalog).unwrap();
        assert_eq!(Catalog["Items"].as_array().unwrap().len(), 3);
        let Request = |Endpoint: &str| ToolCall {
            Id: Endpoint.into(),
            Name: "ScreenCapture".into(),
            Arguments: json!({"Probe":Probe,"Configuration":{
                "TargetId":format!("screen-{Endpoint}"),"BindingRevision":1,"Revision":1,"Name":Endpoint,
                "Source":{"Driver":"Canvas","Endpoint":Endpoint,"Settings":{}},
                "Input":{"Driver":"ReadOnly","Endpoint":"none","Settings":{}},"Extras":[]
            }}),
        };
        let mut Left = Request("left");
        let Right = Request("right");
        let (First, Second) = tokio::join!(
            Node.Execute("peer", Home.path(), &Left),
            Node.Execute("peer", Home.path(), &Right)
        );
        let First = First.unwrap();
        ValidateDocument("ScreenPicture", &First).unwrap();
        assert_eq!(First["Frame"]["Number"], 7);
        assert_eq!(Second.unwrap()["Frame"]["Number"], 9);
        let Refused = |Reply: Result<Value, DeviceFault>| Reply.unwrap_err().Code;
        assert_eq!(
            Refused(Node.Execute("foreign", Home.path(), &Left).await),
            "Phone.Stale"
        );
        Left.Arguments["Configuration"]["Revision"] = json!(2);
        assert!(Node.Execute("peer", Home.path(), &Left).await.is_ok());
        // The same source gives its sound, piece by piece.
        let Hear = |Of: &ToolCall, Recording: Option<&str>| {
            let mut Arguments = Of.Arguments.clone();
            Arguments["Seconds"] = json!(2);
            if let Some(Recording) = Recording {
                Arguments["Recording"] = json!(Recording);
            }
            ToolCall {
                Id: "sound".into(),
                Name: "ScreenSound".into(),
                Arguments,
            }
        };
        let First = Node.Execute("peer", Home.path(), &Hear(&Left, None)).await;
        let First = First.unwrap();
        ValidateDocument("ScreenHeard", &First).unwrap();
        assert_eq!(First["Pcm"].as_str().unwrap().len(), 2 * 48_000 * 4 / 3 * 4);
        let Recording = First["Recording"].as_str();
        let Next = Node
            .Execute("peer", Home.path(), &Hear(&Left, Recording))
            .await;
        assert_eq!(Next.unwrap()["Recording"], First["Recording"]);
        let Silent = Node.Execute("peer", Home.path(), &Hear(&Right, None)).await;
        assert_eq!(Silent.unwrap_err().Message, "Screen unavailable: Sound");
        assert_eq!(
            Refused(Node.Execute("peer", Home.path(), &Request("left")).await),
            "Phone.Stale"
        );
        assert_eq!(
            Node.Execute("peer", Home.path(), &Right).await.unwrap()["Frame"]["Number"],
            9
        );
        Left.Arguments["Probe"]["DeadlineMs"] = json!(1);
        assert_eq!(
            Refused(Node.Execute("peer", Home.path(), &Left).await),
            "Phone.Stale"
        );
        let mut Lost = Right;
        Lost.Arguments["Probe"]["Registration"] = json!(uuid::Uuid::new_v4().to_string());
        assert_eq!(
            Refused(Node.Execute("peer", Home.path(), &Lost).await),
            "Phone.Stale"
        );
        let Absent = Node
            .Execute("peer", Home.path(), &Request("absent"))
            .await
            .unwrap_err();
        assert_eq!(Absent.Code, "Phone.Offline");
        assert!(Absent.Message.starts_with("Screen unavailable: "));

        // The watch-only entry has neither a state nor a pointer.
        let Input = json!({"Driver":"ReadOnly","Endpoint":"none","Settings":{}});
        let Calibrate = Calibration(&Probe, &Input, &Left.Arguments["Configuration"]);
        let Cause = Node
            .Execute("peer", Home.path(), &Calibrate)
            .await
            .unwrap_err()
            .Message;
        assert_eq!(Cause, "Screen unavailable: Pointer");
        assert_eq!(
            Refused(Node.Execute("foreign", Home.path(), &Calibrate).await),
            "Phone.Stale"
        );
        let Check = ToolCall {
            Id: "check".into(),
            Name: "ScreenInputCheck".into(),
            Arguments: json!({"Probe":Probe,"Input":Input}),
        };
        let Cause = Node
            .Execute("peer", Home.path(), &Check)
            .await
            .unwrap_err()
            .Message;
        assert_eq!(Cause, "Screen unavailable: Input");
    }
    fn Calibration(Probe: &Value, Input: &Value, Screen: &Value) -> ToolCall {
        ToolCall {
            Id: "calibrate".into(),
            Name: "ScreenCalibration".into(),
            Arguments: json!({"Probe":Probe,"Screens":[Screen],
                "Input":{"DeviceId":"receiver","NodeId":"peer","Revision":1,"Input":Input}}),
        }
    }
    /// Measures the only video source with the only serial module of this
    /// machine. The pointer of the computer behind them moves.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    #[ignore = "moves the pointer of the computer behind the local capture device and serial module"]
    async fn OneConnectedComputerIsMeasured() {
        let Home = tempfile::tempdir().unwrap();
        let Probe = || json!({"Device":"peer","Registration":*Registration,"DeadlineMs":chrono::Utc::now().timestamp_millis()+5000});
        let Call = |Name: &str, Arguments| ToolCall {
            Id: Name.into(),
            Name: Name.into(),
            Arguments,
        };
        let Scan = Execute("peer", Home.path(), &Call("ScreenInventory", Probe()))
            .await
            .unwrap();
        let Only = |Role: &str| {
            let Found: Vec<_> = Scan["Items"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|Item| Item["Role"] == Role && Item["Driver"] != "ReadOnly")
                .collect();
            assert_eq!(Found.len(), 1, "exactly one {Role}");
            json!({"Driver":Found[0]["Driver"],"Endpoint":Found[0]["Endpoint"],"Settings":{}})
        };
        let Input = Only("Input");
        let State = Call("ScreenInputCheck", json!({"Probe":Probe(),"Input":Input}));
        let State = Execute("peer", Home.path(), &State).await.unwrap();
        assert_eq!(State["State"], "Ready");
        let Screen = json!({"TargetId":"screen-real","BindingRevision":1,"Revision":1,"Name":"Screen","Source":Only("Source"),
            "Input":{"Driver":"ReadOnly","Endpoint":"none","Settings":{}},"Extras":[]});
        let Found = Execute("peer", Home.path(), &Calibration(&Probe(), &Input, &Screen))
            .await
            .unwrap();
        let Place = &Found["Items"][0]["Placement"];
        assert!(
            Place["MaximumError"].as_u64().unwrap() <= Place["ErrorLimit"].as_u64().unwrap(),
            "{Place}"
        );
    }
}
