//! Desktops such as labwc and Sway copy a screen into memory of the client.
use super::{
    Linux::{Film, Monitor},
    *,
};
use ArmillaryHid::Software::Wayland::Connect;
use std::{
    fs::File,
    os::{fd::AsFd, unix::fs::FileExt},
    path::Path,
};
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle, WEnum, delegate_noop,
    globals::{GlobalList, GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer::WlBuffer,
        wl_output::{self, Transform, WlOutput},
        wl_registry::{self, WlRegistry},
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
    },
};
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1::ZxdgOutputManagerV1 as Places,
    zxdg_output_v1::{self, ZxdgOutputV1 as Place},
};
use wayland_protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1::{self, Flags, ZwlrScreencopyFrameV1 as Frame},
    zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1 as Copier,
};

/// A desktop that draws nothing for this long is gone.
const Silence: Duration = Duration::from_secs(2);
fn Failed(Cause: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::other(Cause)
}
struct Output {
    Link: WlOutput,
    Name: String,
    Title: String,
    Area: [i64; 4],
    Turn: Option<Turn>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Shape {
    Format: Format,
    Width: u32,
    Height: u32,
    Stride: u32,
}
/// What the desktop told so far.
#[derive(Default)]
struct Told {
    Outputs: Vec<Output>,
    /// A screen came, went or changed after the start.
    Changed: bool,
    Shape: Option<Shape>,
    Asked: bool,
    Flipped: bool,
    Copied: Option<bool>,
}
pub(crate) struct Desk {
    Queue: EventQueue<Told>,
    /// GNOME and KDE show their screens only with the consent of the person.
    Copier: Option<Copier>,
    /// Only GNOME has this part.
    pub(crate) Gnome: bool,
    Memory: WlShm,
    Told: Told,
}
/// Where red, green and blue are in a pixel, and its size.
fn Order(Format: Format) -> Option<([usize; 3], usize)> {
    Some(match Format {
        Format::Xrgb8888 | Format::Argb8888 => ([2, 1, 0], 4),
        Format::Xbgr8888 | Format::Abgr8888 => ([0, 1, 2], 4),
        Format::Rgb888 => ([2, 1, 0], 3),
        Format::Bgr888 => ([0, 1, 2], 3),
        _ => return None,
    })
}
impl Desk {
    pub(crate) fn Open(Socket: &Path) -> io::Result<Self> {
        let Link = Connect(Socket)?;
        let (Globals, mut Queue) = registry_queue_init::<Told>(&Link).map_err(Failed)?;
        let Handle = Queue.handle();
        let mut Told = Told::default();
        let Copier = Globals.bind(&Handle, 3..=3, ()).ok();
        let Memory: WlShm = Globals.bind(&Handle, 1..=1, ()).map_err(Failed)?;
        let Places: Places = Globals.bind(&Handle, 2..=3, ()).map_err(Failed)?;
        for (Index, Link) in Bound(&Globals, &Handle).into_iter().enumerate() {
            Places.get_xdg_output(&Link, &Handle, Index);
            Told.Outputs.push(Output {
                Link,
                Name: String::new(),
                Title: String::new(),
                Area: [0; 4],
                Turn: Some(Turn::None),
            });
        }
        Queue.roundtrip(&mut Told).map_err(Failed)?;
        Told.Changed = false;
        let Listed = Globals.contents().clone_list();
        Ok(Self {
            Gnome: Listed.iter().any(|Part| Part.interface == "gtk_shell1"),
            Queue,
            Copier,
            Memory,
            Told,
        })
    }
    /// Whether the desktop gives its picture to every program.
    pub(crate) fn Free(&self) -> bool {
        self.Copier.is_some()
    }
    /// Where the monitors are.
    pub(crate) fn Areas(&self) -> Vec<[i64; 4]> {
        self.Told.Outputs.iter().map(|Output| Output.Area).collect()
    }
    pub(super) fn Found(self) -> io::Result<Vec<Monitor>> {
        let Shown = |Output: &Output| Output.Area[2] > 0 && Output.Area[3] > 0;
        let Found = self.Told.Outputs.into_iter().filter(Shown);
        Ok(Found
            .map(|Output| Monitor {
                Mark: Some(Output.Title.clone().into_bytes()),
                Title: Some(Output.Title).filter(|Title| !Title.is_empty()),
                Name: Output.Name,
                Area: Output.Area,
            })
            .collect())
    }
    /// Listens until the desktop told what is needed.
    fn Wait(&mut self, Enough: impl Fn(&Told) -> bool) -> io::Result<()> {
        let Start = Instant::now();
        loop {
            self.Queue
                .dispatch_pending(&mut self.Told)
                .map_err(Failed)?;
            if self.Told.Changed {
                return Err(io::ErrorKind::NotConnected.into());
            }
            if Enough(&self.Told) {
                return Ok(());
            }
            self.Queue.flush().map_err(Failed)?;
            let Left = Silence
                .checked_sub(Start.elapsed())
                .ok_or(io::ErrorKind::TimedOut)?;
            if let Some(Guard) = self.Queue.prepare_read() {
                let Link = Guard.connection_fd();
                let mut Ready = [rustix::event::PollFd::new(
                    &Link,
                    rustix::event::PollFlags::IN,
                )];
                let Left = rustix::event::Timespec::try_from(Left).map_err(Failed)?;
                if rustix::event::poll(&mut Ready, Some(&Left))? > 0 {
                    Guard.read().map_err(Failed)?;
                }
            }
        }
    }
    /// Films until nobody asks any more, or the desktop changes.
    pub(super) fn Show(mut self, Wanted: &str, Film: &mut Film<'_>) -> io::Result<()> {
        let Handle = self.Queue.handle();
        let Copier = self.Copier.clone().ok_or(io::ErrorKind::Unsupported)?;
        let Found = self.Told.Outputs.iter().find(|Seen| Seen.Name == Wanted);
        let Found = Found.ok_or(io::ErrorKind::NotConnected)?;
        let (Screen, Turn) = (Found.Link.clone(), Found.Turn);
        let Turn = Turn.ok_or(io::ErrorKind::Unsupported)?;
        let mut Held: Option<(Shape, File, WlBuffer)> = None;
        let mut Bytes = vec![];
        while Film.Next()? {
            (self.Told.Asked, self.Told.Copied) = (false, None);
            let Frame = Copier.capture_output(1, &Screen, &Handle, ());
            self.Wait(|Told| Told.Asked || Told.Copied.is_some())?;
            let Shape = self.Told.Shape.ok_or(io::ErrorKind::InvalidData)?;
            let (Order, Step) = Order(Shape.Format).ok_or(io::ErrorKind::Unsupported)?;
            let (Width, Height) = (Shape.Width, Shape.Height);
            let Size = u64::from(Shape.Stride) * u64::from(Height);
            if !Valid(Width, Height) || u64::from(Shape.Stride) < u64::from(Width) * Step as u64 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            if Held.as_ref().is_none_or(|(Old, ..)| *Old != Shape) {
                let Name = rustix::fs::memfd_create("screen", rustix::fs::MemfdFlags::CLOEXEC)?;
                let Shared = File::from(Name);
                Shared.set_len(Size)?;
                let Length = i32::try_from(Size).map_err(Failed)?;
                let Pool = self.Memory.create_pool(Shared.as_fd(), Length, &Handle, ());
                let [Wide, High, Stride] = [Width, Height, Shape.Stride].map(|Side| Side as i32);
                let Buffer = Pool.create_buffer(0, Wide, High, Stride, Shape.Format, &Handle, ());
                Pool.destroy();
                if let Some((_, _, Old)) = Held.replace((Shape, Shared, Buffer)) {
                    Old.destroy();
                }
                Bytes.resize(Size as usize, 0);
            }
            let (_, Shared, Buffer) = Held.as_ref().ok_or(io::ErrorKind::InvalidData)?;
            Frame.copy(Buffer);
            self.Wait(|Told| Told.Copied.is_some())?;
            Frame.destroy();
            if self.Told.Copied != Some(true) {
                return Err(io::ErrorKind::NotConnected.into());
            }
            Shared.read_exact_at(&mut Bytes, 0)?;
            let (Flipped, Stride) = (self.Told.Flipped, Shape.Stride as usize);
            let Panel = (Width, Height);
            let Size = Turn.Size(Panel);
            Film.Publish(Size, |Limit| {
                Scaled(Size.0, Size.1, Limit, |Left, Top| {
                    let (Left, Top) = Turn.From(Panel, (Left, Top));
                    let Top = if Flipped { Height - 1 - Top } else { Top };
                    let At = Top as usize * Stride + Left as usize * Step;
                    image::Rgb(Order.map(|Part| Bytes[At + Part]))
                })
            })?;
        }
        Ok(())
    }
}
/// Every screen, with the version that tells its name.
fn Bound(Globals: &GlobalList, Handle: &QueueHandle<Told>) -> Vec<WlOutput> {
    let Listed = Globals.contents().clone_list().into_iter();
    Listed
        .filter(|Global| Global.interface == "wl_output" && Global.version >= 4)
        .enumerate()
        .map(|(Index, Global)| Globals.registry().bind(Global.name, 4, Handle, Index))
        .collect()
}
impl Dispatch<WlRegistry, GlobalListContents> for Told {
    fn event(
        Told: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        Told.Changed = true;
    }
}
impl Dispatch<WlOutput, usize> for Told {
    fn event(
        Told: &mut Self,
        _: &WlOutput,
        Event: wl_output::Event,
        Index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        Told.Changed = true;
        let Some(Output) = Told.Outputs.get_mut(*Index) else {
            return;
        };
        match Event {
            wl_output::Event::Name { name: Name } => Output.Name = Name,
            wl_output::Event::Description { description: Title } => Output.Title = Title,
            wl_output::Event::Geometry {
                transform: Seen, ..
            } => {
                Output.Turn = match Seen {
                    WEnum::Value(Transform::Normal) => Some(Turn::None),
                    WEnum::Value(Transform::_90) => Some(Turn::Quarter),
                    WEnum::Value(Transform::_180) => Some(Turn::Half),
                    WEnum::Value(Transform::_270) => Some(Turn::ThreeQuarters),
                    _ => None,
                }
            }
            _ => {}
        }
    }
}
impl Dispatch<Place, usize> for Told {
    fn event(
        Told: &mut Self,
        _: &Place,
        Event: zxdg_output_v1::Event,
        Index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        Told.Changed = true;
        let Some(Output) = Told.Outputs.get_mut(*Index) else {
            return;
        };
        match Event {
            zxdg_output_v1::Event::LogicalPosition { x: X, y: Y } => {
                (Output.Area[0], Output.Area[1]) = (X.into(), Y.into());
            }
            zxdg_output_v1::Event::LogicalSize {
                width: Width,
                height: Height,
            } => (Output.Area[2], Output.Area[3]) = (Width.into(), Height.into()),
            _ => {}
        }
    }
}
impl Dispatch<Frame, ()> for Told {
    fn event(
        Told: &mut Self,
        _: &Frame,
        Event: zwlr_screencopy_frame_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match Event {
            zwlr_screencopy_frame_v1::Event::Buffer {
                format: WEnum::Value(Format),
                width: Width,
                height: Height,
                stride: Stride,
            } => {
                Told.Shape = Some(Shape {
                    Format,
                    Width,
                    Height,
                    Stride,
                });
            }
            zwlr_screencopy_frame_v1::Event::BufferDone => Told.Asked = true,
            zwlr_screencopy_frame_v1::Event::Flags { flags: Seen } => {
                Told.Flipped = matches!(Seen, WEnum::Value(Seen) if Seen.contains(Flags::YInvert));
            }
            zwlr_screencopy_frame_v1::Event::Ready { .. } => Told.Copied = Some(true),
            zwlr_screencopy_frame_v1::Event::Failed => Told.Copied = Some(false),
            _ => {}
        }
    }
}
delegate_noop!(Told: Places);
delegate_noop!(Told: Copier);
delegate_noop!(Told: ignore WlShm);
delegate_noop!(Told: WlShmPool);
delegate_noop!(Told: ignore WlBuffer);
