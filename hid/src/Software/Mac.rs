//! Keyboard and mouse events that macOS delivers itself. The person allows it
//! once under Privacy & Security, Accessibility.
use super::{
    Desktop, Event, Hold,
    MacRules::{Clicks, Code, Locked},
    Modifier, Part,
};
use core_graphics::{
    display::CGDisplay,
    event::{
        CGEvent, CGEventFlags, CGEventTapLocation, CGEventType, CGMouseButton, EventField,
        ScrollEventUnit,
    },
    event_source::{CGEventSource, CGEventSourceStateID},
    geometry::CGPoint,
};
use macos_accessibility_client::accessibility::{
    application_is_trusted, application_is_trusted_with_prompt,
};
use std::{
    io::{self, ErrorKind},
    process::Command,
    sync::Once,
    time::{Duration, Instant},
};

/// A notch of the wheel, in lines.
const Notch: i32 = 3;
/// The system drops events whose process ends at once.
const Linger: Duration = Duration::from_millis(20);

/// Asks the person once for the right to send input.
pub fn Ask() {
    static Asked: Once = Once::new();
    Asked.call_once(|| {
        application_is_trusted_with_prompt();
    });
}
/// Whether the desktop takes input. Its lock screen belongs to the person.
pub fn Shown() -> bool {
    application_is_trusted() && !Curtain()
}
/// Whether the lock screen is in front.
pub fn Curtain() -> bool {
    let Registry = Command::new("/usr/sbin/ioreg")
        .args(["-n", "Root", "-d1", "-w0"])
        .output();
    Registry.is_ok_and(|Output| Locked(&String::from_utf8_lossy(&Output.stdout)))
}
/// Left, top, width and height of each monitor, in the points that input uses.
pub fn Areas() -> io::Result<Vec<(u32, [f64; 4])>> {
    let Listed = CGDisplay::active_displays().map_err(|_| ErrorKind::NotConnected)?;
    Ok(Listed
        .into_iter()
        .map(|Id| {
            let Area = CGDisplay::new(Id).bounds();
            let (Corner, Size) = (Area.origin, Area.size);
            (Id, [Corner.x, Corner.y, Size.width, Size.height])
        })
        .collect())
}

struct Screen {
    Source: CGEventSource,
    /// Where the pointer was last sent.
    At: Option<CGPoint>,
    Flags: CGEventFlags,
    Pressed: Option<u8>,
    Clicks: Clicks,
}
fn Failed(_: ()) -> io::Error {
    io::Error::other("macOS refused the event")
}
fn Flag(Usage: u8) -> Option<CGEventFlags> {
    Some(match Usage.checked_sub(Modifier)? {
        0 | 4 => CGEventFlags::CGEventFlagControl,
        1 | 5 => CGEventFlags::CGEventFlagShift,
        2 | 6 => CGEventFlags::CGEventFlagAlternate,
        3 | 7 => CGEventFlags::CGEventFlagCommand,
        _ => return None,
    })
}
impl Screen {
    fn Open() -> io::Result<Self> {
        Ok(Self {
            Source: CGEventSource::new(CGEventSourceStateID::HIDSystemState).map_err(Failed)?,
            At: None,
            Flags: CGEventFlags::CGEventFlagNull,
            Pressed: None,
            Clicks: Clicks::default(),
        })
    }
    fn Post(&self, Event: &CGEvent) {
        Event.post(CGEventTapLocation::HID);
    }
    fn Place(&self) -> io::Result<CGPoint> {
        match self.At {
            Some(At) => Ok(At),
            None => Ok(CGEvent::new(self.Source.clone())
                .map_err(Failed)?
                .location()),
        }
    }
    fn Key(&mut self, Usage: u8, Down: bool) -> io::Result<()> {
        let Code = Code(Usage).ok_or(ErrorKind::Unsupported)?;
        if let Some(Flag) = Flag(Usage) {
            self.Flags.set(Flag, Down);
        }
        let Event = CGEvent::new_keyboard_event(self.Source.clone(), Code, Down).map_err(Failed)?;
        // The system marks arrows and the like itself. What is held is ours.
        let Held = CGEventFlags::CGEventFlagControl
            | CGEventFlags::CGEventFlagShift
            | CGEventFlags::CGEventFlagAlternate
            | CGEventFlags::CGEventFlagCommand;
        Event.set_flags((Event.get_flags() - Held) | self.Flags);
        self.Post(&Event);
        Ok(())
    }
    /// The event carries the character. The number of its key is not read.
    fn Letter(&self, Letter: char, Down: bool) -> io::Result<()> {
        let Event = CGEvent::new_keyboard_event(self.Source.clone(), 0, Down).map_err(Failed)?;
        Event.set_flags(CGEventFlags::CGEventFlagNull);
        Event.set_string(Letter.encode_utf8(&mut [0; 4]));
        self.Post(&Event);
        Ok(())
    }
    fn Mouse(&self, Kind: CGEventType, Button: u8, Count: i64) -> io::Result<()> {
        let Named = match Button {
            0 => CGMouseButton::Left,
            1 => CGMouseButton::Right,
            _ => CGMouseButton::Center,
        };
        let Event = CGEvent::new_mouse_event(self.Source.clone(), Kind, self.Place()?, Named)
            .map_err(Failed)?;
        Event.set_flags(self.Flags);
        if Button > 2 {
            Event.set_integer_value_field(EventField::MOUSE_EVENT_BUTTON_NUMBER, Button.into());
        }
        if Count > 0 {
            Event.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, Count);
        }
        self.Post(&Event);
        Ok(())
    }
    fn Button(&mut self, Number: u8, Down: bool) -> io::Result<()> {
        use CGEventType::*;
        if Number > 4 {
            return Err(ErrorKind::Unsupported.into());
        }
        let (Press, Release) = match Number {
            0 => (LeftMouseDown, LeftMouseUp),
            1 => (RightMouseDown, RightMouseUp),
            _ => (OtherMouseDown, OtherMouseUp),
        };
        if Down {
            let At = self.Place()?;
            let Count = self.Clicks.Press(Number, (At.x, At.y), Instant::now());
            self.Mouse(Press, Number, Count)?;
            self.Pressed = Some(Number);
        } else {
            self.Mouse(Release, Number, self.Clicks.Release())?;
            self.Pressed = self.Pressed.filter(|Held| *Held != Number);
        }
        Ok(())
    }
    /// A pointer that moves with a button held is another event than one without.
    fn Move(&mut self, To: CGPoint) -> io::Result<()> {
        self.At = Some(To);
        let (Kind, Button) = match self.Pressed {
            None => (CGEventType::MouseMoved, 0),
            Some(0) => (CGEventType::LeftMouseDragged, 0),
            Some(1) => (CGEventType::RightMouseDragged, 1),
            Some(Other) => (CGEventType::OtherMouseDragged, Other),
        };
        self.Mouse(Kind, Button, 0)
    }
    fn Change(&mut self, Part: Part, Down: bool) -> io::Result<()> {
        match Part {
            Part::Key(Usage) => self.Key(Usage, Down),
            Part::Letter(Letter) => self.Letter(Letter, Down),
            Part::Button(Number) => self.Button(Number, Down),
            Part::Control(_) => Err(ErrorKind::Unsupported.into()),
        }
    }
}
/// The point between the first and the last one of the whole desktop.
fn Point(X: u16, Y: u16) -> io::Result<CGPoint> {
    let Areas = Areas()?;
    let Edge = |Side: usize| Areas.iter().map(move |(_, Area)| Area[Side]);
    let Far = |Side: usize| {
        Areas
            .iter()
            .map(move |(_, Area)| Area[Side] + Area[Side + 2])
    };
    let Along = |Part: u16, Side: usize| {
        let Start = Edge(Side).fold(f64::INFINITY, f64::min);
        let End = Far(Side).fold(f64::NEG_INFINITY, f64::max);
        Start + f64::from(Part) / f64::from(u16::MAX) * (End - Start - 1.0)
    };
    if Areas.is_empty() {
        return Err(ErrorKind::NotConnected.into());
    }
    Ok(CGPoint::new(Along(X, 0), Along(Y, 1)))
}
impl Desktop for Screen {
    fn Deliver(&mut self, Events: &[Event]) -> io::Result<()> {
        // The system drops the events of others without a word.
        if !application_is_trusted() {
            return Err(ErrorKind::PermissionDenied.into());
        }
        for Event in Events {
            match *Event {
                Event::Press(Part) => self.Change(Part, true)?,
                Event::Release(Part) => self.Change(Part, false)?,
                Event::To(X, Y) => self.Move(Point(X, Y)?)?,
                Event::By(X, Y) => {
                    let At = self.Place()?;
                    self.Move(CGPoint::new(At.x + f64::from(X), At.y + f64::from(Y)))?;
                }
                Event::Wheel(Steps) => {
                    let Lines = i32::from(Steps) * Notch;
                    let Turn = CGEvent::new_scroll_event(
                        self.Source.clone(),
                        ScrollEventUnit::LINE,
                        1,
                        Lines,
                        0,
                        0,
                    );
                    self.Post(&Turn.map_err(Failed)?);
                }
            }
        }
        Ok(())
    }
    /// Nothing but the person's choice keeps a release out.
    fn Defer(&mut self, _: &[Event]) -> io::Result<()> {
        Err(ErrorKind::PermissionDenied.into())
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        std::thread::sleep(Linger);
    }
}
/// Holds the keyboard and mouse for the node at the other end.
pub fn Own(Ms: &str, Works: bool) -> io::Result<()> {
    Hold(Ms, Works, Screen::Open)
}
