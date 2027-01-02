//! Keyboard and mouse events for the desktops that take them from programs,
//! such as labwc and Sway.
use super::{
    Desktop, Event,
    Linux::{Control, First, Guarded, Key, Spare},
    Part,
};
use std::{
    fmt::Write as _,
    fs::File,
    io::{self, ErrorKind, Write},
    os::{fd::AsFd, unix::net::UnixStream},
    path::Path,
    time::Instant,
};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_keyboard::KeymapFormat,
        wl_pointer::{Axis, AxisSource, ButtonState},
        wl_registry::{self, WlRegistry},
        wl_seat::WlSeat,
    },
};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1 as Keyboards,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1 as Keyboard,
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1 as Pointers,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1 as Pointer,
};

pub fn Connect(Socket: &Path) -> io::Result<Connection> {
    Connection::from_socket(UnixStream::connect(Socket)?).map_err(Failed)
}
fn Failed(Cause: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::other(Cause)
}
/// Nothing that the desktop tells matters to the one who types.
struct Ears;
impl Dispatch<WlRegistry, GlobalListContents> for Ears {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(Ears: ignore WlSeat);
delegate_noop!(Ears: Keyboards);
delegate_noop!(Ears: Keyboard);
delegate_noop!(Ears: Pointers);
delegate_noop!(Ears: Pointer);

/// Whether the desktop takes input from programs.
pub(super) fn Able(Socket: &Path) -> bool {
    let Names = || {
        let (Globals, _) = registry_queue_init::<Ears>(&Connect(Socket).ok()?).ok()?;
        Some(Globals.contents().clone_list())
    };
    let Names = Names().into_iter().flatten().map(|Global| Global.interface);
    let Needed = [Keyboards::interface().name, Pointers::interface().name];
    Names.filter(|Name| Needed.contains(&Name.as_str())).count() == Needed.len()
}

/// A keyboard with a layout of its own, where spare keys take any character.
pub(super) struct Screen {
    Queue: EventQueue<Ears>,
    Keyboard: Keyboard,
    Pointer: Pointer,
    Spare: Spare,
    Modifiers: u32,
    Began: Instant,
}
/// The keys from here on have no other use in the layout.
const Free: u8 = 247;
/// What each modifier from the left Ctrl to the right Super stands for.
const Masks: [u32; 8] = [4, 1, 8, 64, 4, 1, 8, 64];
/// The five buttons as Linux numbers them, from the left one on.
pub const Buttons: std::ops::Range<u32> = 0x110..0x115;

fn Layout(Letters: &[(u8, char)]) -> String {
    let (mut Codes, mut Symbols) = (String::new(), String::new());
    for (Code, Letter) in Letters {
        let _ = write!(Codes, " <A{Code}> = {Code};");
        let _ = write!(Symbols, " key <A{Code}> {{ [ U{:04X} ] }};", *Letter as u32);
    }
    format!(
        "xkb_keymap {{
xkb_keycodes \"armillary\" {{ include \"evdev+aliases(qwerty)\"{Codes} }};
xkb_types \"armillary\" {{ include \"complete\" }};
xkb_compat \"armillary\" {{ include \"complete\" }};
xkb_symbols \"armillary\" {{ include \"pc+us+inet(evdev)\"{Symbols} }};
}};
"
    )
}
impl Screen {
    pub(super) fn Open(Socket: &Path) -> io::Result<Self> {
        let Link = Connect(Socket)?;
        let (Globals, Queue) = registry_queue_init::<Ears>(&Link).map_err(Failed)?;
        let Handle = Queue.handle();
        let Seat: WlSeat = Globals.bind(&Handle, 1..=1, ()).map_err(Failed)?;
        let Keys: Keyboards = Globals.bind(&Handle, 1..=1, ()).map_err(Failed)?;
        let Mice: Pointers = Globals.bind(&Handle, 1..=1, ()).map_err(Failed)?;
        let mut Here = Self {
            Keyboard: Keys.create_virtual_keyboard(&Seat, &Handle, ()),
            Pointer: Mice.create_virtual_pointer(Some(&Seat), &Handle, ()),
            Queue,
            Spare: Spare::New(Free..=u8::MAX - 1),
            Modifiers: 0,
            Began: Instant::now(),
        };
        Here.Teach()?;
        Here.Settle()?;
        Ok(Here)
    }
    /// Gives the desktop the layout as it is now.
    fn Teach(&self) -> io::Result<()> {
        let Text = Layout(&self.Spare.Used().collect::<Vec<_>>());
        let Name = rustix::fs::memfd_create("layout", rustix::fs::MemfdFlags::CLOEXEC)?;
        let mut Shared = File::from(Name);
        Shared.write_all(Text.as_bytes())?;
        Shared.write_all(&[0])?;
        let Size = Text.len() as u32 + 1;
        self.Keyboard
            .keymap(KeymapFormat::XkbV1.into(), Shared.as_fd(), Size);
        Ok(())
    }
    /// Waits until the desktop has done everything.
    fn Settle(&mut self) -> io::Result<()> {
        self.Queue.roundtrip(&mut Ears).map(drop).map_err(Failed)
    }
    fn Now(&self) -> u32 {
        self.Began.elapsed().as_millis() as u32
    }
    fn Change(&mut self, Part: Part, Down: bool) -> io::Result<()> {
        let Unknown = ErrorKind::Unsupported;
        let Code = match Part {
            Part::Button(Number) => {
                let Code = Buttons.clone().nth(Number.into()).ok_or(Unknown)?;
                let State = if Down {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                };
                self.Pointer.button(self.Now(), Code, State);
                self.Pointer.frame();
                return Ok(());
            }
            Part::Key(Usage) => Key(Usage).ok_or(Unknown)?,
            Part::Control(Usage) => Control(Usage).ok_or(Unknown)?,
            Part::Letter(Letter) => {
                let (Code, Fresh) = self.Spare.Take(Letter).ok_or(Unknown)?;
                if Fresh {
                    self.Teach()?;
                }
                Code
            }
        };
        self.Keyboard
            .key(self.Now(), (Code - First).into(), Down.into());
        if let Part::Key(Usage @ 224..) = Part {
            let Mask = Masks[usize::from(Usage - 224) % Masks.len()];
            self.Modifiers = if Down {
                self.Modifiers | Mask
            } else {
                self.Modifiers & !Mask
            };
            self.Keyboard.modifiers(self.Modifiers, 0, 0, 0);
        }
        Ok(())
    }
}
impl Desktop for Screen {
    fn Deliver(&mut self, Events: &[Event]) -> io::Result<()> {
        let Presses = |Event: &Event| matches!(Event, Event::Press(_));
        if Events.iter().any(Presses) && Guarded() {
            return Err(ErrorKind::PermissionDenied.into());
        }
        for Event in Events {
            let Now = self.Now();
            match *Event {
                Event::Press(Part) => {
                    self.Change(Part, true)?;
                    continue;
                }
                Event::Release(Part) => {
                    self.Change(Part, false)?;
                    continue;
                }
                Event::By(X, Y) => self.Pointer.motion(Now, X.into(), Y.into()),
                Event::To(X, Y) => {
                    let Range = u16::MAX.into();
                    self.Pointer
                        .motion_absolute(Now, X.into(), Y.into(), Range, Range);
                }
                Event::Wheel(Steps) => {
                    // A notch is fifteen units, and down counts as more.
                    let Steps = -i32::from(Steps);
                    let Axis = Axis::VerticalScroll;
                    self.Pointer.axis_source(AxisSource::Wheel);
                    self.Pointer
                        .axis_discrete(Now, Axis, f64::from(Steps) * 15.0, Steps);
                }
            }
            self.Pointer.frame();
        }
        self.Settle()
    }
    /// Nothing keeps a release out of these desktops.
    fn Defer(&mut self, Events: &[Event]) -> io::Result<()> {
        self.Deliver(Events)
    }
}
