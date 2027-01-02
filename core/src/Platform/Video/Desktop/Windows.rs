//! Windows hands out the picture of each monitor. It withdraws it while the
//! lock screen or a confirmation of the system is shown.
use super::*;
use crate::Screens::DesktopPart;
use std::convert::Infallible;
use windows_capture::{
    d3d11::StagingTexture,
    dxgi_duplication_api::{
        DxgiDuplicationApi, DxgiDuplicationFormat, DxgiDuplicationFrame, Error as Lost,
    },
    monitor::Monitor,
};
use winsafe::{
    CURSORINFO, DEVMODE, EnumDisplayDevices, EnumDisplaySettings, GetCursorInfo, GmidxEnum, co,
};

#[derive(Clone)]
pub(crate) struct Screen {
    Endpoint: String,
    Title: Option<String>,
    /// The name of its place on the desktop, such as `\\.\DISPLAY2`.
    Name: String,
    Part: Option<DesktopPart>,
    Corner: (i32, i32),
    Shown: Arc<std::sync::atomic::AtomicBool>,
}
struct Display {
    Name: String,
    Identity: String,
    Kind: String,
    Area: [i64; 4],
    Corner: (i32, i32),
}
/// Every monitor of the desktop, with its area in physical pixels.
fn Displays() -> Vec<Display> {
    let Adapters: Vec<String> = EnumDisplayDevices(None, None)
        .map_while(Result::ok)
        .filter(|Adapter| {
            Adapter
                .StateFlags
                .has(co::DISPLAY_DEVICE::ATTACHED_TO_DESKTOP)
        })
        .map(winsafe::DISPLAY_DEVICE::DeviceName)
        .collect();
    Adapters
        .into_iter()
        .filter_map(|Name| {
            let mut Mode = DEVMODE::default();
            EnumDisplaySettings(
                Some(&Name),
                GmidxEnum::Enum(co::ENUM_SETTINGS::CURRENT),
                &mut Mode,
            )
            .ok()?;
            let Flags = Some(co::EDD::GET_DEVICE_INTERFACE_NAME);
            let (Identity, Kind) = EnumDisplayDevices(Some(&Name), Flags)
                .next()
                .and_then(Result::ok)
                .map(|Monitor| (Monitor.DeviceID(), Monitor.DeviceString()))?;
            let At = Mode.dmPosition();
            Some(Display {
                Name,
                Identity,
                Kind,
                Area: [
                    At.x.into(),
                    At.y.into(),
                    Mode.dmPelsWidth.into(),
                    Mode.dmPelsHeight.into(),
                ],
                Corner: (At.x, At.y),
            })
        })
        .collect()
}
fn Find(Name: &str) -> Option<Monitor> {
    Monitor::enumerate()
        .ok()?
        .into_iter()
        .find(|Monitor| Monitor.device_name().is_ok_and(|Found| Found == Name))
}
fn Found() -> Vec<Screen> {
    let Displays = Displays();
    let Areas: Vec<_> = Displays.iter().map(|Display| Display.Area).collect();
    let Whole = Whole(&Areas);
    Displays
        .into_iter()
        .map(|Display| {
            let Named = Find(&Display.Name)
                .and_then(|Monitor| Monitor.name().ok())
                .filter(|Name| !Name.trim().is_empty());
            Screen {
                Endpoint: format!("{:x}", Sha256::digest(Display.Identity.as_bytes())),
                Title: Named.or(Some(Display.Kind)),
                Name: Display.Name,
                Corner: Display.Corner,
                Part: Whole.and_then(|Whole| DesktopPart::Of(Display.Area, Whole)),
                Shown: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            }
        })
        .collect()
}
/// Where the pointer is, counted from a corner, unless a program hides it.
fn Pointer(Corner: (i32, i32)) -> Option<(i32, i32)> {
    let mut Info = CURSORINFO::default();
    GetCursorInfo(&mut Info).ok()?;
    let At = Info.ptScreenPost;
    (Info.flags == co::CURSOR::SHOWING).then_some((At.x - Corner.0, At.y - Corner.1))
}
fn Failed(Cause: impl std::fmt::Display) -> io::Error {
    io::Error::other(Cause.to_string())
}
fn Open(Name: &str) -> io::Result<DxgiDuplicationApi> {
    let Monitor = Find(Name).ok_or(io::ErrorKind::NotConnected)?;
    DxgiDuplicationApi::new_options(Monitor, &[DxgiDuplicationFormat::Bgra8]).map_err(Failed)
}
/// What a picture is made from, and what stays of it for a screen at rest.
struct Film<'a> {
    Publisher: &'a mut Publisher,
    Demand: watch::Receiver<Wanted>,
    Geometry: Uuid,
    /// The size of the panel, as the first picture tells it.
    Panel: Option<(u32, u32)>,
    Turn: Turn,
    /// Takes every picture from the graphics card.
    Copy: Option<StagingTexture>,
    /// Where the monitor begins on the desktop.
    Corner: (i32, i32),
    /// The last picture to watch, without the pointer.
    Last: Option<RgbImage>,
    /// When the last published picture was asked for.
    Served: Option<Instant>,
}
impl Film<'_> {
    fn Publish(&mut self, Draw: impl Fn(u32) -> io::Result<RgbImage>) -> io::Result<()> {
        let Wanted = *self.Demand.borrow();
        let Panel = self.Panel.ok_or(io::ErrorKind::InvalidData)?;
        let (Size, Pointer) = (self.Turn.Size(Panel), Pointer(self.Corner));
        self.Served = Some(Wanted.At);
        self.Publisher
            .Publish(self.Geometry, Size, Wanted.Readable, |Limit| {
                let mut Image = Draw(Limit)?;
                if let Some(At) = Pointer {
                    Mark(&mut Image, At, Size);
                }
                Ok(Image)
            })
    }
    fn Take(&mut self, mut Frame: DxgiDuplicationFrame<'_>) -> io::Result<()> {
        let Panel = (Frame.width(), Frame.height());
        if *self.Panel.get_or_insert(Panel) != Panel
            || !Valid(Panel.0, Panel.1)
            || Frame.format() != DxgiDuplicationFormat::Bgra8
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut Copy = match self.Copy.take() {
            Some(Copy) => Copy,
            None => {
                let Format = Frame.texture_desc().Format;
                StagingTexture::new(Frame.device(), Panel.0, Panel.1, Format).map_err(Failed)?
            }
        };
        let mut Buffer = Frame.buffer_with(&mut Copy).map_err(Failed)?;
        let Row = Buffer.row_pitch() as usize;
        let Bytes: &[u8] = Buffer.as_raw_buffer();
        let Turn = self.Turn;
        if Row < Panel.0 as usize * 4 || Bytes.len() < Row * Panel.1 as usize {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let (Width, Height) = Turn.Size(Panel);
        let Draw = |Limit| {
            Scaled(Width, Height, Limit, |Left, Top| {
                let (X, Y) = Turn.From(Panel, (Left, Top));
                let At = Row * Y as usize + X as usize * 4;
                image::Rgb([Bytes[At + 2], Bytes[At + 1], Bytes[At]])
            })
        };
        let Small = Draw(Preview);
        self.Publish(|Limit| {
            Ok(if Limit == Preview {
                Small.clone()
            } else {
                Draw(Limit)
            })
        })?;
        drop(Buffer);
        self.Last = Some(Small);
        self.Copy = Some(Copy);
        Ok(())
    }
    /// Answers a request while nothing on the screen moves. It yields false
    /// when that takes the whole picture, which the system gives to a new start.
    fn Rest(&mut self) -> io::Result<bool> {
        let Wanted = *self.Demand.borrow();
        if self.Served >= Some(Wanted.At) {
            return Ok(true);
        }
        if Wanted.Readable > self.Publisher.Served {
            return Ok(false);
        }
        let Some(Image) = self.Last.take() else {
            return Ok(false);
        };
        self.Publish(|_| Ok(Image.clone()))?;
        self.Last = Some(Image);
        Ok(true)
    }
}
impl Screen {
    /// Films until nobody asks any more. An error ends one opening of the monitor.
    fn Show(
        &self,
        Demand: &watch::Receiver<Wanted>,
        Publisher: &mut Publisher,
        Seen: &mut Instant,
    ) -> io::Result<()> {
        let mut Mirror = Open(&self.Name)?;
        let Turn = match Mirror.duplication_desc().Rotation {
            2 => Turn::Quarter,
            3 => Turn::Half,
            4 => Turn::ThreeQuarters,
            _ => Turn::None,
        };
        let mut Film = Film {
            Publisher,
            Demand: Demand.clone(),
            Geometry: Uuid::new_v4(),
            Panel: None,
            Turn,
            Copy: None,
            Corner: self.Corner,
            Last: None,
            Served: None,
        };
        // The first frame after an opening tells only where the pointer is, and
        // its picture is black. The one of the screen follows at once.
        let mut Opened = Some(Instant::now());
        while !Demand.borrow().Unused() && Demand.has_changed().is_ok() {
            let Start = Instant::now();
            if Opened.is_some_and(|Opened| Opened.elapsed() > Patience) {
                return Err(io::ErrorKind::TimedOut.into());
            }
            match Mirror.acquire_next_frame(0) {
                Ok(Frame) if Opened.is_some() && Frame.frame_info().AccumulatedFrames == 0 => {}
                Err(Lost::Timeout) if Opened.is_some() => std::thread::sleep(Glance),
                Ok(Frame) => {
                    Film.Take(Frame)?;
                    Opened = None;
                    *Seen = Instant::now();
                    std::thread::sleep(Pace.saturating_sub(Start.elapsed()));
                }
                Err(Lost::Timeout) => {
                    if !Film.Rest()? {
                        Mirror = Mirror
                            .recreate_options(&[DxgiDuplicationFormat::Bgra8])
                            .map_err(Failed)?;
                        Opened = Some(Instant::now());
                    }
                    std::thread::sleep(Glance);
                    *Seen = Instant::now();
                }
                Err(Cause) => return Err(Failed(Cause)),
            }
        }
        Ok(())
    }
}
impl Device for Screen {
    const Driver: &'static str = Driver;
    type Mode = Infallible;
    async fn Ports() -> Vec<Self> {
        match tokio::task::spawn_blocking(Found).await {
            Ok(Listed) => Listed,
            Err(Cause) => {
                crate::Diagnostic(format_args!("Screens unavailable ({Cause})"));
                vec![]
            }
        }
    }
    fn Endpoint(&self) -> &str {
        &self.Endpoint
    }
    fn Title(&self) -> Option<String> {
        self.Title.clone()
    }
    fn Place(&self) -> Option<String> {
        Some(self.Name.trim_start_matches(r"\\.\").to_owned())
    }
    fn Describe(&self) -> Capabilities {
        Placed(self.Part)
    }
    async fn Modes(&self) -> io::Result<Option<Vec<Infallible>>> {
        Ok(None)
    }
    fn Name(Mode: &Infallible) -> String {
        match *Mode {}
    }
    fn Present(&self) -> bool {
        self.Shown.load(Ordering::Acquire)
    }
    fn Guarded() -> bool {
        !ArmillaryHid::Software::Windows::Shown()
    }
    fn Sound(&self) -> Option<Vec<tokio::process::Command>> {
        crate::Platform::Helpers::Recorder().map(|Recorder| vec![Recorder])
    }
    async fn Run(
        self,
        _: Option<Infallible>,
        Demand: watch::Receiver<Wanted>,
        Publisher: &mut Publisher,
    ) -> io::Result<()> {
        let Ended = Persist(&Demand, |Seen| self.Show(&Demand, Publisher, Seen));
        self.Shown.store(false, Ordering::Release);
        Ended
    }
}
