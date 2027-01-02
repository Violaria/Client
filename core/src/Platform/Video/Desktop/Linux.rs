//! The screens of a Linux desktop, whichever kind it is.
use super::*;
use crate::Platform::Portal as Consent;
use crate::Screens::DesktopPart;
use ArmillaryHid::Software::Linux::{Place, Shown};
use std::convert::Infallible;

/// How often the lock screen is asked for while somebody watches.
const Check: Duration = Duration::from_secs(2);

/// What a desktop tells of one monitor.
pub(super) struct Monitor {
    /// The connector, such as `DP-1`.
    pub(super) Name: String,
    pub(super) Title: Option<String>,
    /// What tells this monitor from another one at the same connector.
    pub(super) Mark: Option<Vec<u8>>,
    pub(super) Area: [i64; 4],
}
#[derive(Clone)]
pub(crate) struct Screen {
    Endpoint: String,
    Title: Option<String>,
    Name: String,
    Part: Option<DesktopPart>,
    /// Where the monitor is on the whole desktop.
    Area: [i64; 4],
    Ready: Arc<std::sync::atomic::AtomicBool>,
}
/// The pictures of one monitor while the desktop stays as it is.
pub(super) struct Film<'a> {
    Demand: &'a watch::Receiver<Wanted>,
    Publisher: &'a mut Publisher,
    Seen: &'a mut Instant,
    Geometry: Uuid,
    /// The last request.
    Served: Option<Wanted>,
    Checked: Instant,
    Began: Instant,
}
impl Film<'_> {
    /// Waits for the next request, until nobody asks any more.
    pub(super) fn Next(&mut self) -> io::Result<bool> {
        std::thread::sleep(Pace.saturating_sub(self.Began.elapsed()));
        loop {
            if self.Demand.borrow().Unused() || self.Demand.has_changed().is_err() {
                return Ok(false);
            }
            let Wanted = *self.Demand.borrow();
            if self.Served.is_none_or(|Served| Served.At < Wanted.At) {
                self.Served = Some(Wanted);
                if self.Checked.elapsed() > Check {
                    Free()?;
                    self.Checked = Instant::now();
                }
                self.Began = Instant::now();
                return Ok(true);
            }
            std::thread::sleep(Glance);
        }
    }
    pub(super) fn Publish(
        &mut self,
        Size: (u32, u32),
        Draw: impl Fn(u32) -> RgbImage,
    ) -> io::Result<()> {
        let Clear = self.Served.and_then(|Served| Served.Readable);
        let Draw = |Limit| Ok(Draw(Limit));
        self.Publisher.Publish(self.Geometry, Size, Clear, Draw)?;
        *self.Seen = Instant::now();
        Ok(())
    }
}
/// The lock screen belongs to the person.
fn Free() -> io::Result<()> {
    if Shown() {
        return Ok(());
    }
    Err(io::ErrorKind::PermissionDenied.into())
}
fn Found() -> io::Result<Vec<Screen>> {
    let Monitors = match Place::Find().ok_or(io::ErrorKind::NotConnected)? {
        Place::X11 { Display, Authority } => {
            X11::Desk::Open(&Display, Authority.as_deref())?.Found()?
        }
        Place::Wayland(Socket) => {
            let Desk = Wayland::Desk::Open(&Socket)?;
            if !Desk.Free() && !Consent::Ask() {
                return Ok(vec![]);
            }
            Desk.Found()?
        }
    };
    let Areas: Vec<_> = Monitors.iter().map(|Monitor| Monitor.Area).collect();
    let Whole = Whole(&Areas);
    Ok(Monitors
        .into_iter()
        .map(|Monitor| {
            let mut Identity = Sha256::new();
            Identity.update(&Monitor.Name);
            if let Some(Mark) = &Monitor.Mark {
                Identity.update(Mark);
            }
            Screen {
                Endpoint: format!("{:x}", Identity.finalize()),
                Title: Monitor.Title,
                Name: Monitor.Name,
                Area: Monitor.Area,
                Part: Whole.and_then(|Whole| DesktopPart::Of(Monitor.Area, Whole)),
                Ready: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            }
        })
        .collect())
}
impl Screen {
    fn Show(
        &self,
        Demand: &watch::Receiver<Wanted>,
        Publisher: &mut Publisher,
        Seen: &mut Instant,
    ) -> io::Result<()> {
        Free()?;
        let mut Film = Film {
            Demand,
            Publisher,
            Seen,
            Geometry: Uuid::new_v4(),
            Served: None,
            Checked: Instant::now(),
            Began: Instant::now(),
        };
        match Place::Find().ok_or(io::ErrorKind::NotConnected)? {
            Place::X11 { Display, Authority } => {
                X11::Desk::Open(&Display, Authority.as_deref())?.Show(&self.Name, &mut Film)
            }
            Place::Wayland(Socket) => {
                let Desk = Wayland::Desk::Open(&Socket)?;
                match Desk.Free() {
                    true => Desk.Show(&self.Name, &mut Film),
                    false => Portal::Show(self.Area, &mut Film),
                }
            }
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
            // Most computers that run the client as a service have no desktop.
            Err(Cause) if Cause.kind() == io::ErrorKind::NotConnected => vec![],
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
        Some(self.Name.clone())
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
        Place::Find().is_some() && (!Shown() || Consent::Withheld())
    }
    /// The monitor of the output that plays, through either sound server.
    fn Sound(&self) -> Option<Vec<tokio::process::Command>> {
        let mut Pulse = tokio::process::Command::new("parec");
        Pulse.args([
            "--device=@DEFAULT_MONITOR@",
            "--format=s16le",
            "--rate=48000",
            "--channels=2",
            "--latency-msec=50",
            "--raw",
        ]);
        let mut Pipe = tokio::process::Command::new("pw-record");
        Pipe.args(["--properties={ stream.capture.sink = true }"])
            .args(["--format=s16", "--rate=48000", "--channels=2", "-"]);
        Some(vec![Pulse, Pipe])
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
