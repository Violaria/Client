//! The monitors of a Mac. The person allows it once under Privacy & Security,
//! Screen Recording. Each picture is taken when one is asked for.
use super::*;
use crate::Screens::DesktopPart;
use ArmillaryHid::Software::Mac::{Areas, Curtain};
use core_graphics::{access::ScreenCaptureAccess, display::CGDisplay};
use screencapturekit::{
    prelude::{
        PixelFormat, SCContentFilter, SCDisplay, SCError, SCShareableContent, SCStreamConfiguration,
    },
    screenshot_manager::{CGImageExt, SCScreenshotManager},
};
use std::{convert::Infallible, sync::Once};

/// The longest side of a picture to read from, before it is made smaller.
const Sharp: u32 = 4096;
/// How often the lock screen is asked for while somebody watches.
const Check: Duration = Duration::from_secs(2);

#[derive(Clone)]
pub(crate) struct Screen {
    Endpoint: String,
    Title: Option<String>,
    Id: u32,
    Area: [i64; 4],
    Part: Option<DesktopPart>,
    Ready: Arc<std::sync::atomic::AtomicBool>,
}
fn Failed(Cause: SCError) -> io::Error {
    io::Error::other(Cause.to_string())
}
/// Asks the person once for the right to read the screen.
fn Allowed() -> bool {
    static Asked: Once = Once::new();
    let Access = ScreenCaptureAccess;
    Access.preflight() || {
        Asked.call_once(|| {
            Access.request();
        });
        Access.preflight()
    }
}
/// The names of the monitors. Reading them takes the system a while, so they
/// are kept until an unknown monitor appears.
fn Names(Ids: &[u32]) -> BTreeMap<u32, String> {
    static Known: std::sync::Mutex<BTreeMap<u32, String>> = std::sync::Mutex::new(BTreeMap::new());
    let Ok(mut Kept) = Known.lock() else {
        return BTreeMap::new();
    };
    if Ids.iter().any(|Id| !Kept.contains_key(Id)) {
        let Told = std::process::Command::new("/usr/sbin/system_profiler")
            .args(["SPDisplaysDataType", "-json"])
            .output();
        if let Ok(Told) = Told {
            *Kept = MonitorNames(&Told.stdout);
        }
    }
    Kept.clone()
}
fn Found() -> io::Result<Vec<Screen>> {
    Allowed();
    let Areas: Vec<(u32, [i64; 4])> = Areas()?
        .into_iter()
        .map(|(Id, Area)| (Id, Area.map(|Side| Side.round() as i64)))
        .collect();
    let Ids: Vec<u32> = Areas.iter().map(|(Id, _)| *Id).collect();
    let Names = Names(&Ids);
    let Whole = Whole(&Areas.iter().map(|(_, Area)| *Area).collect::<Vec<_>>());
    let Mark = |Id: u32| {
        let Panel = CGDisplay::new(Id);
        [
            Panel.vendor_number(),
            Panel.model_number(),
            Panel.serial_number(),
        ]
    };
    let Marks: Vec<_> = Ids.iter().map(|Id| Mark(*Id)).collect();
    Ok(Areas
        .into_iter()
        .zip(&Marks)
        .map(|((Id, Area), Mark)| {
            let mut Identity = Sha256::new();
            for Part in Mark {
                Identity.update(Part.to_le_bytes());
            }
            // Two monitors that say the same are told apart by their connector.
            if Marks.iter().filter(|Other| *Other == Mark).count() > 1 {
                Identity.update(CGDisplay::new(Id).unit_number().to_le_bytes());
            }
            Screen {
                Endpoint: format!("{:x}", Identity.finalize()),
                Title: Names.get(&Id).cloned(),
                Id,
                Area,
                Part: Whole.and_then(|Whole| DesktopPart::Of(Area, Whole)),
                Ready: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            }
        })
        .collect())
}
/// The lock screen belongs to the person, and so does the choice to be seen.
fn Free() -> io::Result<()> {
    if Allowed() && !Curtain() {
        return Ok(());
    }
    Err(io::ErrorKind::PermissionDenied.into())
}
fn Filter(Id: u32) -> io::Result<SCContentFilter> {
    let Shared = SCShareableContent::get().map_err(Failed)?;
    let Display: SCDisplay = Shared
        .displays()
        .into_iter()
        .find(|Display| Display.display_id() == Id)
        .ok_or(io::ErrorKind::NotConnected)?;
    SCContentFilter::create()
        .with_display(&Display)
        .with_excluding_windows(&[])
        .build()
        .map_err(Failed)
}
impl Screen {
    /// Films until nobody asks any more. An error ends one opening of the monitor.
    fn Show(
        &self,
        Demand: &watch::Receiver<Wanted>,
        Publisher: &mut Publisher,
        Seen: &mut Instant,
    ) -> io::Result<()> {
        Free()?;
        let Filter = Filter(self.Id)?;
        // A point has several pixels on a fine panel.
        let Scale = f64::from(Filter.point_pixel_scale());
        let Side = |Points: i64| (Points as f64 * Scale).round() as u32;
        let (Width, Height) = (Side(self.Area[2]), Side(self.Area[3]));
        let Geometry = Uuid::new_v4();
        let (mut Served, mut Checked): (Option<Instant>, _) = (None, Instant::now());
        loop {
            let Wanted = *Demand.borrow();
            if Wanted.Unused() || Demand.has_changed().is_err() {
                return Ok(());
            }
            if Served.is_some_and(|Served| Served >= Wanted.At) {
                std::thread::sleep(Glance);
                continue;
            }
            if Checked.elapsed() > Check {
                Free()?;
                Checked = Instant::now();
            }
            // A new place or size on the desktop needs a new opening.
            let Now = CGDisplay::new(self.Id).bounds();
            let Now = [Now.origin.x, Now.origin.y, Now.size.width, Now.size.height];
            if Now.map(|Side| Side.round() as i64) != self.Area {
                return Err(io::ErrorKind::NotConnected.into());
            }
            let Start = Instant::now();
            let Full = Wanted.Readable > Publisher.Served;
            // The system makes a picture to watch small itself.
            let Size = Fit(Width, Height, if Full { Sharp } else { Preview });
            let Setup = SCStreamConfiguration::new()
                .with_width(Size.0)
                .with_height(Size.1)
                .with_pixel_format(PixelFormat::BGRA)
                .with_shows_cursor(true);
            let Image = SCScreenshotManager::capture_image(&Filter, &Setup).map_err(Failed)?;
            let Taken = (Image.width() as u32, Image.height() as u32);
            let Bytes = Image.bgra_data().map_err(Failed)?;
            let Draw = |Limit| PackedPixels(Taken.0, Taken.1, Limit, &Bytes);
            Publisher.Publish(Geometry, (Width, Height), Wanted.Readable, Draw)?;
            Served = Some(Wanted.At);
            *Seen = Instant::now();
            std::thread::sleep(Pace.saturating_sub(Start.elapsed()));
        }
    }
}
impl Device for Screen {
    const Driver: &'static str = Driver;
    type Mode = Infallible;
    async fn Ports() -> Vec<Self> {
        let Found = tokio::task::spawn_blocking(Found).await;
        match Found.map_err(io::Error::other).flatten() {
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
        Some(format!("Display {}", self.Id))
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
        self.Ready.load(Ordering::Acquire)
    }
    fn Guarded() -> bool {
        Free().is_err()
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
        self.Ready.store(false, Ordering::Release);
        Ended
    }
}
