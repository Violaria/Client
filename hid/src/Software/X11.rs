//! Keyboard and mouse events that an X11 desktop delivers itself.
use super::{
    Desktop, Event,
    Linux::{Control, First, Key, Spare},
    Part,
};
use std::{
    io::{self, ErrorKind},
    path::Path,
};
use x11rb::{
    connection::{Connection, RequestConnection},
    protocol::{
        randr::ConnectionExt as Monitors,
        xproto::{self, ConnectionExt},
        xtest::ConnectionExt as Fake,
    },
    reexports::x11rb_protocol::parse_display::parse_display,
    rust_connection::{DefaultStream, RustConnection},
};

/// The connection, and the window that holds the whole desktop.
pub fn Connect(
    Display: &str,
    Authority: Option<&Path>,
) -> io::Result<(RustConnection, xproto::Window)> {
    let Address = parse_display(Some(Display)).map_err(io::Error::other)?;
    let Cookie = Authority
        .and_then(|Path| std::fs::read(Path).ok())
        .and_then(|File| Cookie(&File, Address.display));
    let (Name, Data) = match Cookie {
        Some(Data) => (Method.to_vec(), Data),
        None => (vec![], vec![]),
    };
    let Stream = Address
        .connect_instruction()
        .find_map(|Way| DefaultStream::connect(&Way).ok())
        .ok_or(ErrorKind::NotConnected)?
        .0;
    let Screen = usize::from(Address.screen);
    let Server = RustConnection::connect_to_stream_with_auth_info(Stream, Screen, Name, Data)
        .map_err(io::Error::other)?;
    let Root = Server.setup().roots[Screen].root;
    Ok((Server, Root))
}
/// Whether a lock screen or screen saver covers the desktop. None of them tell
/// the login service, but each keeps a window of its own above all others,
/// which the window manager has no part in and which fills a monitor.
pub(super) fn Covered(Server: &RustConnection, Root: xproto::Window) -> io::Result<bool> {
    let Listed = Server.query_tree(Root).map_err(Failed)?;
    let Listed = Listed.reply().map_err(Failed)?.children;
    let Monitors = Server.randr_get_monitors(Root, true).map_err(Failed)?;
    let Monitors = Monitors.reply().map_err(Failed)?.monitors;
    let Monitors = Monitors.iter().map(|Seen| {
        let Corner = [Seen.x, Seen.y].map(i32::from);
        (Corner, [Seen.width, Seen.height].map(i32::from))
    });
    let Monitors: Vec<Area> = Monitors.collect();
    for Window in Listed.into_iter().rev() {
        // A window can close at any time.
        let (Ok(Kind), Ok(Place)) = (
            Server
                .get_window_attributes(Window)
                .map_err(Failed)?
                .reply(),
            Server.get_geometry(Window).map_err(Failed)?.reply(),
        ) else {
            continue;
        };
        let Drawn = Kind.class == xproto::WindowClass::INPUT_OUTPUT;
        let Area = (
            [Place.x, Place.y].map(i32::from),
            [Place.width, Place.height].map(i32::from),
        );
        if Drawn
            && Kind.map_state == xproto::MapState::VIEWABLE
            && Monitors.iter().any(|Monitor| Meets(Area, *Monitor))
        {
            let Fills = Monitors.iter().any(|Monitor| Contains(Area, *Monitor));
            return Ok(Kind.override_redirect && Fills);
        }
    }
    Ok(false)
}
/// The upper left corner and the size.
type Area = ([i32; 2], [i32; 2]);
fn Meets(One: Area, Other: Area) -> bool {
    (0..2).all(|Side| {
        One.0[Side] < Other.0[Side] + Other.1[Side] && Other.0[Side] < One.0[Side] + One.1[Side]
    })
}
fn Contains(Outer: Area, Inner: Area) -> bool {
    (0..2).all(|Side| {
        Outer.0[Side] <= Inner.0[Side]
            && Outer.0[Side] + Outer.1[Side] >= Inner.0[Side] + Inner.1[Side]
    })
}
const Method: &[u8] = b"MIT-MAGIC-COOKIE-1";
/// The secret for a display. Each entry of the file is a family of two bytes,
/// then an address, a display, a method and the secret, each after its length.
fn Cookie(File: &[u8], Display: u16) -> Option<Vec<u8>> {
    fn Field<'a>(Rest: &mut &'a [u8]) -> Option<&'a [u8]> {
        let (Size, After) = Rest.split_first_chunk()?;
        let (Text, After) = After.split_at_checked(u16::from_be_bytes(*Size).into())?;
        *Rest = After;
        Some(Text)
    }
    let Number = Display.to_string();
    let mut Rest = File;
    loop {
        Rest = Rest.get(2..)?;
        let [_, Mine, Kind, Secret] = [(); 4].map(|()| Field(&mut Rest));
        let (Mine, Kind, Secret) = (Mine?, Kind?, Secret?);
        if (Mine.is_empty() || Mine == Number.as_bytes()) && Kind == Method {
            return Some(Secret.to_vec());
        }
    }
}
/// Buttons four to seven are the wheel.
fn Button(Number: u8) -> Option<u8> {
    [1, 3, 2, 8, 9].get(usize::from(Number)).copied()
}
fn Symbol(Letter: char) -> u32 {
    match Letter as u32 {
        Code @ (0x20..=0x7e | 0xa0..=0xff) => Code,
        Code => 0x0100_0000 | Code,
    }
}
pub(super) struct Screen {
    Server: RustConnection,
    Root: xproto::Window,
    Spare: Spare,
    /// How many symbols the layout has for a key.
    Width: u8,
}
/// How long a program may take to read the last character.
const Linger: std::time::Duration = std::time::Duration::from_millis(150);
fn Failed(Cause: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::other(Cause)
}
impl Screen {
    pub(super) fn Open(Display: &str, Authority: Option<&Path>) -> io::Result<Self> {
        let (Server, Root) = Connect(Display, Authority)?;
        Server
            .extension_information("XTEST")
            .map_err(Failed)?
            .ok_or(ErrorKind::Unsupported)?;
        let (Low, High) = (Server.setup().min_keycode, Server.setup().max_keycode);
        let Layout = Server
            .get_keyboard_mapping(Low, High - Low + 1)
            .map_err(Failed)?
            .reply()
            .map_err(Failed)?;
        let Width = Layout.keysyms_per_keycode;
        let Spare = (Low..=High)
            .zip(Layout.keysyms.chunks(Width.into()))
            .filter(|(_, Symbols)| Symbols.iter().all(|Symbol| *Symbol == 0))
            .map(|(Code, _)| Code);
        let Spare = Spare::New(Spare);
        Ok(Self {
            Server,
            Root,
            Spare,
            Width,
        })
    }
    fn Map(&self, Code: u8, Symbol: u32) -> io::Result<()> {
        let Symbols: Vec<u32> = (0..self.Width)
            .map(|Level| if Level < 2 { Symbol } else { 0 })
            .collect();
        self.Server
            .change_keyboard_mapping(1, Code, self.Width, &Symbols)
            .map_err(Failed)?
            .check()
            .map_err(Failed)
    }
    fn Letter(&mut self, Letter: char) -> io::Result<u8> {
        let (Code, Fresh) = self.Spare.Take(Letter).ok_or(ErrorKind::Unsupported)?;
        if Fresh {
            self.Map(Code, Symbol(Letter))?;
        }
        Ok(Code)
    }
    fn Fake(&self, Kind: u8, Detail: u8, At: (i16, i16)) -> io::Result<()> {
        self.Server
            .xtest_fake_input(Kind, Detail, 0, self.Root, At.0, At.1, 0)
            .map(drop)
            .map_err(Failed)
    }
    fn Change(&mut self, Part: Part, Down: bool) -> io::Result<()> {
        let Unknown = ErrorKind::Unsupported;
        let (Code, Kinds) = match Part {
            Part::Key(Usage) => (Key(Usage).ok_or(Unknown)?, KeyKinds),
            Part::Control(Usage) => (Control(Usage).ok_or(Unknown)?, KeyKinds),
            Part::Letter(Letter) => (self.Letter(Letter)?, KeyKinds),
            Part::Button(Number) => (Button(Number).ok_or(Unknown)?, ButtonKinds),
        };
        self.Fake(if Down { Kinds.0 } else { Kinds.1 }, Code, (0, 0))
    }
    /// Waits until the server has done everything.
    fn Settle(&self) -> io::Result<()> {
        self.Server
            .get_input_focus()
            .map_err(Failed)?
            .reply()
            .map(drop)
            .map_err(Failed)
    }
}
const KeyKinds: (u8, u8) = (xproto::KEY_PRESS_EVENT, xproto::KEY_RELEASE_EVENT);
const ButtonKinds: (u8, u8) = (xproto::BUTTON_PRESS_EVENT, xproto::BUTTON_RELEASE_EVENT);
impl Desktop for Screen {
    fn Deliver(&mut self, Events: &[Event]) -> io::Result<()> {
        let Presses = |Event: &Event| matches!(Event, Event::Press(_));
        if Events.iter().any(Presses) && Covered(&self.Server, self.Root)? {
            return Err(ErrorKind::PermissionDenied.into());
        }
        for Event in Events {
            match *Event {
                Event::Press(Part) => self.Change(Part, true)?,
                Event::Release(Part) => self.Change(Part, false)?,
                Event::By(X, Y) => self.Fake(xproto::MOTION_NOTIFY_EVENT, 1, (X, Y))?,
                Event::To(X, Y) => {
                    let Size = self.Server.get_geometry(self.Root).map_err(Failed)?;
                    let Size = Size.reply().map_err(Failed)?;
                    let At = |Part: u16, Size: u16| {
                        let Last = u32::from(Size.saturating_sub(1));
                        ((u32::from(Part) * Last + 32_767) / 65_535) as i16
                    };
                    let At = (At(X, Size.width), At(Y, Size.height));
                    self.Fake(xproto::MOTION_NOTIFY_EVENT, 0, At)?;
                }
                Event::Wheel(Steps) => {
                    let Code = if Steps > 0 { 4 } else { 5 };
                    for _ in 0..Steps.unsigned_abs() {
                        self.Fake(ButtonKinds.0, Code, (0, 0))?;
                        self.Fake(ButtonKinds.1, Code, (0, 0))?;
                    }
                }
            }
        }
        self.Settle()
    }
    /// Nothing keeps a release out of an X11 desktop.
    fn Defer(&mut self, Events: &[Event]) -> io::Result<()> {
        self.Deliver(Events)
    }
    /// The server knows which keys are down, whatever character they had.
    fn Free(&mut self, _: &[Part]) -> io::Result<()> {
        let Keys = self.Server.query_keymap().map_err(Failed)?;
        let Keys = Keys.reply().map_err(Failed)?.keys;
        for Code in First..=255 {
            if Keys[usize::from(Code / 8)] & 1 << (Code % 8) != 0 {
                self.Fake(KeyKinds.1, Code, (0, 0))?;
            }
        }
        for Number in (0..5).filter_map(Button) {
            self.Fake(ButtonKinds.1, Number, (0, 0))?;
        }
        self.Settle()
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        let Used: Vec<u8> = self.Spare.Used().map(|(Code, _)| Code).collect();
        if !Used.is_empty() {
            std::thread::sleep(Linger);
        }
        for Code in Used {
            if self.Map(Code, 0).is_err() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    use crate::{Contact, Keys, Output, Report, Software::Session};
    use std::{
        io::{BufRead, BufReader},
        process::{Child, Command, Stdio},
        time::Duration,
    };
    use x11rb::{protocol::Event as Seen, wrapper::ConnectionExt as Sync};

    #[test]
    fn TheSecretOfTheDisplayIsFound() {
        let Entry = |Number: &str, Kind: &[u8], Secret: &[u8]| {
            let mut File = vec![1, 0];
            for Text in [b"host".as_slice(), Number.as_bytes(), Kind, Secret] {
                File.extend((Text.len() as u16).to_be_bytes());
                File.extend(Text);
            }
            File
        };
        let File = [
            Entry("1", Method, b"first"),
            Entry("0", b"OTHER", b"second"),
            Entry("0", Method, b"third"),
        ]
        .concat();
        assert_eq!(Cookie(&File, 0).unwrap(), b"third");
        assert_eq!(Cookie(&File, 7), None);
        assert_eq!(Cookie(&File[..File.len() - 1], 0), None);
    }
    struct Virtual(Child, String);
    impl Virtual {
        fn Start() -> Self {
            let mut Server = Command::new("Xvfb")
                .args(["-displayfd", "1", "-screen", "0", "1920x1080x24"])
                .args(["-nolisten", "tcp"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let mut Number = String::new();
            BufReader::new(Server.stdout.as_mut().unwrap())
                .read_line(&mut Number)
                .unwrap();
            let Display = format!(":{}", Number.trim());
            Self(Server, Display)
        }
    }
    impl Drop for Virtual {
        fn drop(&mut self) {
            self.0.kill().unwrap();
            self.0.wait().unwrap();
        }
    }
    /// A window over the whole desktop that reads what it is sent, as
    /// programs do: a key by the layout at the time it gets to it.
    #[test]
    #[ignore = "starts Xvfb"]
    fn AWindowReceivesKeysTextAndThePointer() {
        let Server = Virtual::Start();
        let (Window, Root) = Connect(&Server.1, None).unwrap();
        let Id = Window.generate_id().unwrap();
        let Wanted = xproto::EventMask::KEY_PRESS
            | xproto::EventMask::BUTTON_PRESS
            | xproto::EventMask::BUTTON_RELEASE;
        let Values = xproto::CreateWindowAux::new().event_mask(Wanted);
        let Class = xproto::WindowClass::INPUT_OUTPUT;
        Window
            .create_window(0, Id, Root, 0, 0, 1920, 1080, 0, Class, 0, &Values)
            .unwrap();
        Window.map_window(Id).unwrap();
        let Parent = xproto::InputFocus::PARENT;
        Window.sync().unwrap();
        Window.set_input_focus(Parent, Id, 0u32).unwrap();
        Window.sync().unwrap();
        let Read = || {
            std::thread::sleep(Duration::from_millis(30));
            let (mut Symbols, mut Buttons) = (vec![], vec![]);
            while let Some(Event) = Window.poll_for_event().unwrap() {
                match Event {
                    Seen::KeyPress(Key) => {
                        let Map = Window.get_keyboard_mapping(Key.detail, 1).unwrap();
                        Symbols.push(Map.reply().unwrap().keysyms[0]);
                    }
                    Seen::ButtonPress(Button) => {
                        Buttons.push((Button.detail, Button.root_x, Button.root_y));
                    }
                    _ => {}
                }
            }
            (Symbols, Buttons)
        };
        let mut Here = Session::Start(Screen::Open(&Server.1, None).unwrap());
        // A lock screen over it takes the keys away.
        let Cover = Window.generate_id().unwrap();
        let Alone = xproto::CreateWindowAux::new().override_redirect(1);
        Window
            .create_window(0, Cover, Root, 0, 0, 1920, 1080, 0, Class, 0, &Alone)
            .unwrap();
        for (Shown, Kind) in [(true, Some(ErrorKind::PermissionDenied)), (false, None)] {
            match Shown {
                true => Window.map_window(Cover).unwrap(),
                false => Window.unmap_window(Cover).unwrap(),
            };
            Window.sync().unwrap();
            assert_eq!(Covered(&Window, Root).unwrap(), Shown);
            let Sent = Here.Send(Report::Character('x'));
            assert_eq!(Sent.err().map(|Cause| Cause.kind()), Kind);
            Here.Release().unwrap();
            assert_eq!(Read().0.len(), usize::from(!Shown));
        }
        let Text = "Aé文字🙂 kleine Übung, 再来一次吧。";
        let mut Typed = vec![];
        for Letter in Text.chars() {
            Here.Send(Report::Character(Letter)).unwrap();
            Here.Release().unwrap();
            Typed.extend(Read().0);
        }
        assert_eq!(Typed, Text.chars().map(Symbol).collect::<Vec<_>>());
        Here.Send(Keys::Chord("Ctrl+Left").unwrap()).unwrap();
        Here.Release().unwrap();
        assert_eq!(Read().0, [0xffe3, 0xff51]);

        let At = |X, Y, Buttons, Wheel| Report::AbsolutePointer {
            Buttons,
            Position: Contact { X, Y },
            Wheel,
        };
        for Step in [
            At(0, 0, 1, 0),
            At(65_535, 65_535, 0, 0),
            At(32_768, 32_768, 2, 0),
            At(32_768, 32_768, 0, -2),
        ] {
            Here.Send(Step).unwrap();
        }
        let Middle = (960, 540);
        assert_eq!(
            Read().1,
            [
                (1, 0, 0),
                (3, Middle.0, Middle.1),
                (5, Middle.0, Middle.1),
                (5, Middle.0, Middle.1)
            ]
        );
        // Another process releases what a lost one held.
        Here.Send(Keys::Chord("Shift+B").unwrap()).unwrap();
        Here.Send(At(9, 9, 1, 0)).unwrap();
        let Down = || {
            let Keys = Window.query_keymap().unwrap().reply().unwrap().keys;
            let Mask = Window.query_pointer(Root).unwrap().reply().unwrap().mask;
            (Keys.iter().any(|Byte| *Byte != 0), u16::from(Mask) & 0x1f00)
        };
        assert_eq!(Down(), (true, 0x100));
        Screen::Open(&Server.1, None).unwrap().Free(&[]).unwrap();
        assert_eq!(Down(), (false, 0));
        // The layout is as it was.
        Here.Close().unwrap();
        drop(Here);
        let Layout = Window.get_keyboard_mapping(8, 248).unwrap();
        let Layout = Layout.reply().unwrap().keysyms;
        assert!(!Layout.contains(&Symbol('文')));
    }
}
