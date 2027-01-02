//! A keyboard and mouse without hardware. Every report becomes the presses,
//! releases and moves that this computer's own system delivers.
use crate::{Connection, Contact, Device, Output, Presses, Receiver, Report, Status};
use serde::{Deserialize, Serialize};
use std::io::{ErrorKind, Result};

#[cfg(target_os = "linux")]
pub mod Linux;
#[cfg(target_os = "macos")]
pub mod Mac;
#[cfg(any(test, target_os = "macos"))]
mod MacRules;
#[cfg(target_os = "linux")]
pub mod Portal;
#[cfg(target_os = "linux")]
pub mod Wayland;
#[cfg(windows)]
pub mod Windows;
#[cfg(target_os = "linux")]
pub mod X11;

/// The argument with which a client runs as the owner of the input.
pub const Owner: &str = "--own-input";
/// What follows for the process that does the work.
pub const Worker: &str = "--worker";
/// Starts this program again with other arguments.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub fn Myself() -> Result<std::process::Command> {
    // The file itself may have been replaced by an update.
    #[cfg(target_os = "linux")]
    return Ok(std::process::Command::new("/proc/self/exe"));
    #[cfg(target_os = "macos")]
    return Ok(std::process::Command::new(std::env::current_exe()?));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut Program = std::process::Command::new(std::env::current_exe()?);
        Program.creation_flags(Windows::NoWindow);
        Ok(Program)
    }
}
/// Holds the keyboard and mouse for the node at the other end of standard
/// input, and releases everything once it goes quiet. A system keeps what a
/// process pressed after its end, so another one waits to release it then.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn Hold<D: Desktop>(Ms: &str, Works: bool, Open: impl FnOnce() -> Result<D>) -> Result<()> {
    use crate::{
        Reset,
        Service::{Reply, Requests, Serve},
    };
    let Limit = crate::Watchdog(Ms)?;
    if !Works {
        let mut Program = Myself()?;
        Program.args([Owner, Ms, Worker]);
        let (Status, Held) = Watch(Program)?;
        if !Held.is_empty() {
            Open()?.Free(&Held)?;
        }
        return match Status.success() {
            true => Ok(()),
            false => Err(ErrorKind::BrokenPipe.into()),
        };
    }
    let Requests = Requests();
    Requests
        .recv_timeout(Reset)
        .map_err(|_| ErrorKind::TimedOut)?;
    let mut Here = Session::Start(Told {
        Desktop: Open()?,
        Held: vec![],
        Watcher: std::io::stderr(),
    });
    let Ended = Serve(&mut Here, Requests, Limit, Reply);
    Here.Close()?;
    Ended
}
/// Runs the process that does the work, and yields what it left pressed.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn Watch(mut Program: std::process::Command) -> Result<(std::process::ExitStatus, Vec<Part>)> {
    use std::io::{BufRead, BufReader};
    let mut Running = Program.stderr(std::process::Stdio::piped()).spawn()?;
    let Lines = Running.stderr.take().ok_or(ErrorKind::BrokenPipe)?;
    let (Tell, Told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for Line in BufReader::new(Lines).lines().map_while(Result::ok) {
            if let Ok(Held) = serde_json::from_str::<Vec<Part>>(&Line)
                && Tell.send(Held).is_err()
            {
                break;
            }
        }
    });
    let Status = Running.wait()?;
    // Another process may keep the pipe open, so its end is not waited for.
    let Brief = std::time::Duration::from_millis(50);
    let mut Held = vec![];
    while let Ok(Later) = Told.recv_timeout(Brief) {
        Held = Later;
    }
    Ok((Status, Held))
}
/// A desktop that tells the process which watches over it what is about to be
/// held, and what no longer is.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
struct Told<D: Desktop, W: std::io::Write> {
    Desktop: D,
    Held: Vec<Part>,
    Watcher: W,
}
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
impl<D: Desktop, W: std::io::Write> Told<D, W> {
    fn Tell(&mut self) -> Result<()> {
        let Line = serde_json::to_string(&self.Held)?;
        writeln!(self.Watcher, "{Line}")?;
        self.Watcher.flush()
    }
}
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
impl<D: Desktop, W: std::io::Write> Desktop for Told<D, W> {
    fn Deliver(&mut self, Events: &[Event]) -> Result<()> {
        let Before = self.Held.clone();
        for Event in Events {
            if let Event::Press(Part) = Event
                && !self.Held.contains(Part)
            {
                self.Held.push(*Part);
            }
        }
        if self.Held != Before {
            self.Tell()?;
        }
        let Sent = self.Desktop.Deliver(Events);
        let Most = self.Held.len();
        match &Sent {
            Ok(()) => self
                .Held
                .retain(|Part| !Events.contains(&Event::Release(*Part))),
            Err(Cause) if Cause.kind() == ErrorKind::PermissionDenied => self.Held = Before,
            Err(_) => {}
        }
        if self.Held.len() != Most {
            // A release that was not told is only done twice.
            drop(self.Tell());
        }
        Sent
    }
    fn Defer(&mut self, Events: &[Event]) -> Result<()> {
        self.Desktop.Defer(Events)
    }
}
/// The scan code of a key, from its HID usage. Above 0xff it is an extended one.
#[cfg(any(test, target_os = "linux", windows))]
fn ScanCode(Usage: u8) -> Option<u16> {
    const Letters: [u16; 26] = [
        0x1e, 0x30, 0x2e, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, 0x31, 0x18,
        0x19, 0x10, 0x13, 0x1f, 0x14, 0x16, 0x2f, 0x11, 0x2d, 0x15, 0x2c,
    ];
    // Enter to Slash, then Caps Lock.
    const Signs: [u16; 18] = [
        0x1c, 0x01, 0x0e, 0x0f, 0x39, 0x0c, 0x0d, 0x1a, 0x1b, 0x2b, 0x2b, 0x27, 0x28, 0x29, 0x33,
        0x34, 0x35, 0x3a,
    ];
    // Print Screen to Up, then the number pad and the keys after it.
    const Others: [u16; 32] = [
        0x137, 0x46, 0x45, 0x152, 0x147, 0x149, 0x153, 0x14f, 0x151, 0x14d, 0x14b, 0x150, 0x148,
        0x145, 0x135, 0x37, 0x4a, 0x4e, 0x11c, 0x4f, 0x50, 0x51, 0x4b, 0x4c, 0x4d, 0x47, 0x48,
        0x49, 0x52, 0x53, 0x56, 0x15d,
    ];
    const Modifiers: [u16; 8] = [0x1d, 0x2a, 0x38, 0x15b, 0x11d, 0x36, 0x138, 0x15c];
    let At = |Table: &[u16], First: u8| Table.get(usize::from(Usage - First)).copied();
    match Usage {
        4..=29 => At(&Letters, 4),
        30..=39 => Some(u16::from(Usage) - 28),
        40..=57 => At(&Signs, 40),
        58..=67 => Some(u16::from(Usage) + 1),
        68 | 69 => Some(u16::from(Usage) + 19),
        70..=101 => At(&Others, 70),
        104..=114 => Some(u16::from(Usage) - 4),
        115 => Some(0x76),
        224..=231 => At(&Modifiers, 224),
        _ => None,
    }
}

/// What can be held down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Part {
    /// A key by its HID usage, which names its place on the keyboard.
    Key(u8),
    Control(u16),
    /// A character as it is, whatever the keyboard layout.
    Letter(char),
    /// A mouse button, counted from zero.
    Button(u8),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    Press(Part),
    Release(Part),
    /// The whole desktop lies between zero and the largest coordinate.
    To(u16, u16),
    By(i16, i16),
    Wheel(i8),
}
pub trait Desktop {
    /// Delivers the events in order. An error of kind PermissionDenied means
    /// that none of them had an effect, as the person has to act first.
    fn Deliver(&mut self, Events: &[Event]) -> Result<()>;
    /// Takes care that the events are delivered once the person has acted.
    fn Defer(&mut self, Events: &[Event]) -> Result<()>;
    /// Releases what a session held, now or once the person has acted.
    fn Free(&mut self, Held: &[Part]) -> Result<()> {
        let Events = Releases(Held);
        // A key can open the very dialog that keeps its release out.
        match self.Deliver(&Events) {
            Err(Cause) if Cause.kind() == ErrorKind::PermissionDenied => self.Defer(&Events),
            Sent => Sent,
        }
    }
}

fn Bits(Value: u8, Name: impl Fn(u8) -> Part) -> Vec<Part> {
    (0..8)
        .filter(|Bit| Value & 1 << Bit != 0)
        .map(Name)
        .collect()
}
const Modifier: u8 = 224;
/// What a report holds down, with the modifiers first.
fn Parts(Report: &Report) -> Vec<Part> {
    match Report {
        Report::Keyboard { Modifiers, Keys } => {
            let mut Parts = Bits(*Modifiers, |Bit| Part::Key(Modifier + Bit));
            Parts.extend(Keys.iter().filter(|Key| **Key != 0).copied().map(Part::Key));
            Parts
        }
        Report::Pointer { Buttons, .. } | Report::AbsolutePointer { Buttons, .. } => {
            Bits(*Buttons, Part::Button)
        }
        Report::Consumer { Usage: 0 } | Report::Touch { .. } => vec![],
        Report::Consumer { Usage } => vec![Part::Control(*Usage)],
        Report::Character(Letter) => vec![Part::Letter(*Letter)],
    }
}
fn Releases(Held: &[Part]) -> Vec<Event> {
    Held.iter().rev().copied().map(Event::Release).collect()
}
/// The way from what is held to what the report asks for. The pointer moves
/// before a button changes.
fn Changes(Held: &[Part], Report: &Report) -> Result<(Device, Vec<Event>)> {
    let (Device, Move, Turn) = match *Report {
        Report::Keyboard { .. } | Report::Character(_) => (Device::Keyboard, None, 0),
        Report::Consumer { .. } => (Device::Consumer, None, 0),
        Report::Pointer { X, Y, Wheel, .. } => {
            let Move = (X != 0 || Y != 0).then_some(Event::By(X, Y));
            (Device::Pointer, Move, Wheel)
        }
        Report::AbsolutePointer {
            Position: Contact { X, Y },
            Wheel,
            ..
        } => (Device::Pointer, Some(Event::To(X, Y)), Wheel),
        Report::Touch { .. } => return Err(ErrorKind::Unsupported.into()),
    };
    let Wanted = Parts(Report);
    let Gone: Vec<Part> = Held
        .iter()
        .filter(|Part| !Wanted.contains(Part))
        .copied()
        .collect();
    let mut Events: Vec<Event> = Move.into_iter().collect();
    Events.extend(Releases(&Gone));
    let New = Wanted.into_iter().filter(|Part| !Held.contains(Part));
    Events.extend(New.map(Event::Press));
    Events.extend((Turn != 0).then_some(Event::Wheel(Turn)));
    Ok((Device, Events))
}

pub struct Session<D: Desktop> {
    Desktop: D,
    Pressed: Presses,
    State: Connection,
}
impl<D: Desktop> Session<D> {
    pub fn Start(Desktop: D) -> Self {
        Self {
            Desktop,
            Pressed: Presses::default(),
            State: Connection::Ready,
        }
    }
    fn Held(&self, Device: Device) -> Vec<Part> {
        self.Pressed(Device)
            .map_or_else(Vec::new, |Report| Parts(&Report))
    }
}
impl<D: Desktop> Output for Session<D> {
    fn Send(&mut self, Report: Report) -> Result<()> {
        if self.State != Connection::Ready {
            return Err(ErrorKind::NotConnected.into());
        }
        let Device = match Report {
            Report::Keyboard { .. } | Report::Character(_) => Device::Keyboard,
            Report::Consumer { .. } => Device::Consumer,
            _ => Device::Pointer,
        };
        let (Device, Events) = Changes(&self.Held(Device), &Report)?;
        // A system that fails for another reason may have taken some of them.
        // What the report holds is then released with the rest.
        let Sent = match Events.is_empty() {
            true => Ok(()),
            false => self.Desktop.Deliver(&Events),
        };
        if !matches!(&Sent, Err(Cause) if Cause.kind() == ErrorKind::PermissionDenied) {
            self.Pressed
                .Record(Device, Report, !Parts(&Report).is_empty());
        }
        Sent
    }
    fn Status(&self) -> Status {
        Status {
            Connection: self.State,
            Receiver: Receiver::Registered,
        }
    }
    fn Pressed(&self, Device: Device) -> Option<Report> {
        self.Pressed.0[Device.Index()]
    }
    fn ReleaseDevice(&mut self, Device: Device) -> Result<()> {
        let Held = self.Held(Device);
        if !Held.is_empty() {
            self.Desktop.Free(&Held)?;
            self.Pressed.0[Device.Index()] = None;
        }
        Ok(())
    }
    fn Close(&mut self) -> Result<()> {
        if self.State == Connection::Closed {
            return Ok(());
        }
        self.Release()?;
        self.State = Connection::Closed;
        Ok(())
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    use crate::Keys;
    use Event::*;
    use Part::*;

    #[derive(Default)]
    struct Screen {
        Seen: Vec<Event>,
        Deferred: Vec<Event>,
        Locked: bool,
    }
    impl Desktop for Screen {
        fn Deliver(&mut self, Events: &[Event]) -> Result<()> {
            if self.Locked {
                return Err(ErrorKind::PermissionDenied.into());
            }
            self.Seen.extend(Events);
            Ok(())
        }
        fn Defer(&mut self, Events: &[Event]) -> Result<()> {
            self.Deferred.extend(Events);
            Ok(())
        }
    }
    fn Point(Buttons: u8, X: u16, Turn: i8) -> Report {
        Report::AbsolutePointer {
            Buttons,
            Position: Contact { X, Y: 9 },
            Wheel: Turn,
        }
    }

    #[test]
    fn AChordIsReleasedInTheOppositeOrder() {
        let mut Here = Session::Start(Screen::default());
        Here.Send(Keys::Chord("Ctrl+Shift+A").unwrap()).unwrap();
        Here.Release().unwrap();
        let Keys = [Key(224), Key(225), Key(4)];
        let mut Expected: Vec<Event> = Keys.map(Press).into();
        Expected.extend(Keys.into_iter().rev().map(Release));
        assert_eq!(Here.Desktop.Seen, Expected);
        // Nothing is left to release.
        Here.Close().unwrap();
        assert_eq!(Here.Desktop.Seen.len(), 6);
        assert!(Here.Send(Point(0, 1, 0)).is_err());
    }
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    #[test]
    fn TheWatcherKnowsWhatIsHeld() {
        let mut Here = Session::Start(Told {
            Desktop: Screen::default(),
            Held: vec![],
            Watcher: vec![],
        });
        let Last = |Here: &Session<Told<Screen, Vec<u8>>>| -> Vec<Part> {
            let Text = String::from_utf8(Here.Desktop.Watcher.clone()).unwrap();
            serde_json::from_str(Text.lines().last().unwrap()).unwrap()
        };
        Here.Send(Point(1, 1, 0)).unwrap();
        Here.Send(Keys::Chord("Shift+B").unwrap()).unwrap();
        assert_eq!(Last(&Here), [Button(0), Key(225), Key(5)]);
        Here.ReleaseDevice(crate::Device::Keyboard).unwrap();
        assert_eq!(Last(&Here), [Button(0)]);
        // A refused key is not held.
        Here.Desktop.Desktop.Locked = true;
        assert!(Here.Send(Keys::Chord("A").unwrap()).is_err());
        assert_eq!(Last(&Here), [Button(0)]);
        Here.Desktop.Desktop.Locked = false;
        Here.Close().unwrap();
        assert!(Last(&Here).is_empty());
    }
    #[test]
    fn ADragHoldsTheButtonWhileThePointerMoves() {
        let mut Here = Session::Start(Screen::default());
        for Step in [
            Point(0, 1, 0),
            Point(1, 1, 0),
            Point(1, 7, 0),
            Point(0, 8, -2),
        ] {
            Here.Send(Step).unwrap();
        }
        assert_eq!(
            Here.Desktop.Seen,
            [
                To(1, 9),
                To(1, 9),
                Press(Button(0)),
                To(7, 9),
                To(8, 9),
                Release(Button(0)),
                Wheel(-2)
            ]
        );
    }
    #[test]
    fn AnyCharacterIsTypedAsItIs() {
        let mut Here = Session::Start(Screen::default());
        for Mark in ['a', '\u{1f642}'] {
            Here.Send(Report::Character(Mark)).unwrap();
            Here.Release().unwrap();
        }
        let Typed = ['a', '\u{1f642}'].map(Letter);
        assert_eq!(
            Here.Desktop.Seen,
            Typed
                .into_iter()
                .flat_map(|Part| [Press(Part), Release(Part)])
                .collect::<Vec<_>>()
        );
    }
    #[test]
    fn AKeyIsFoundByItsPlaceOnTheKeyboard() {
        // A, 1, 0, F10, F11, F13, F24, right Alt and the left arrow.
        for (Usage, Code) in [
            (4, 0x1e),
            (30, 2),
            (39, 11),
            (67, 0x44),
            (68, 0x57),
            (104, 0x64),
            (115, 0x76),
            (230, 0x138),
            (80, 0x14b),
        ] {
            assert_eq!(ScanCode(Usage), Some(Code), "{Usage}");
        }
    }
    #[test]
    fn ALockedScreenRefusesInputAndGetsTheReleaseLater() {
        let mut Here = Session::Start(Screen::default());
        Here.Send(Keys::Chord("Enter").unwrap()).unwrap();
        // The key opened a dialog of the system.
        Here.Desktop.Locked = true;
        Here.Release().unwrap();
        assert_eq!(Here.Desktop.Deferred, [Release(Key(40))]);
        let Refused = Here.Send(Point(1, 1, 0)).unwrap_err();
        assert_eq!(Refused.kind(), ErrorKind::PermissionDenied);
        // The refused button is not held, so that nothing is left to release.
        Here.Close().unwrap();
        assert_eq!(Here.Desktop.Deferred.len(), 1);
    }
}
