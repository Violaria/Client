//! Keyboard and mouse events that Windows delivers itself. It takes them only
//! for the desktop that is shown, and for windows with no more rights than
//! this process. While one with more rights is in front, it drops them all and
//! reports them as sent.
use super::{Desktop, Event, Hold, Myself, Part, ScanCode};
use std::{
    io::{self, ErrorKind},
    process::Stdio,
    time::{Duration, Instant},
};
use winsafe::{
    GetCursorPos, HDESK, HPROCESS, HWND, HwKbMouse, KEYBDINPUT, MOUSEINPUT, SendInput, SysResult,
    TokenInfo, co,
};

/// The argument with which a client releases what a dialog of the system kept out.
pub const Releaser: &str = "--release-input";
pub const NoWindow: u32 = 0x0800_0000;
/// How long a release waits for the person.
const Patience: Duration = Duration::from_secs(3600);

fn Control(Usage: u16) -> Option<co::VK> {
    Some(match Usage {
        0xe2 => co::VK::VOLUME_MUTE,
        0xea => co::VK::VOLUME_DOWN,
        0xe9 => co::VK::VOLUME_UP,
        0xb5 => co::VK::MEDIA_NEXT_TRACK,
        0xb6 => co::VK::MEDIA_PREV_TRACK,
        0xcd => co::VK::MEDIA_PLAY_PAUSE,
        0x224 => co::VK::BROWSER_BACK,
        0x223 => co::VK::BROWSER_HOME,
        _ => return None,
    })
}
fn Mouse(Flags: co::MOUSEEVENTF, (X, Y): (i32, i32), Data: i32) -> HwKbMouse {
    HwKbMouse::Mouse(MOUSEINPUT {
        dx: X,
        dy: Y,
        mouseData: Data.cast_unsigned(),
        dwFlags: Flags,
        ..Default::default()
    })
}
fn Change(Part: Part, Down: bool) -> Option<Vec<HwKbMouse>> {
    use co::{KEYEVENTF, MOUSEEVENTF};
    let Edge = if Down {
        KEYEVENTF::NoValue
    } else {
        KEYEVENTF::KEYUP
    };
    if let Part::Button(Number) = Part {
        let (Press, Release, Data) = match Number {
            0 => (MOUSEEVENTF::LEFTDOWN, MOUSEEVENTF::LEFTUP, 0),
            1 => (MOUSEEVENTF::RIGHTDOWN, MOUSEEVENTF::RIGHTUP, 0),
            2 => (MOUSEEVENTF::MIDDLEDOWN, MOUSEEVENTF::MIDDLEUP, 0),
            3 | 4 => (MOUSEEVENTF::XDOWN, MOUSEEVENTF::XUP, i32::from(Number) - 2),
            _ => return None,
        };
        let Flags = if Down { Press } else { Release };
        return Some(vec![Mouse(Flags, (0, 0), Data)]);
    }
    let Key = |Key, Scan, Flags: KEYEVENTF| {
        HwKbMouse::Kb(KEYBDINPUT {
            wVk: Key,
            wScan: Scan,
            dwFlags: Flags | Edge,
            ..Default::default()
        })
    };
    Some(match Part {
        Part::Key(Usage) => {
            let Code = ScanCode(Usage)?;
            let Extended = if Code > 0xff {
                KEYEVENTF::EXTENDEDKEY
            } else {
                KEYEVENTF::NoValue
            };
            vec![Key(
                co::VK::NoValue,
                Code & 0xff,
                KEYEVENTF::SCANCODE | Extended,
            )]
        }
        // One event for each unit of the character in UTF-16.
        Part::Letter(Letter) => Letter
            .encode_utf16(&mut [0; 2])
            .iter()
            .map(|Unit| Key(co::VK::NoValue, *Unit, KEYEVENTF::UNICODE))
            .collect(),
        Part::Control(Usage) => vec![Key(Control(Usage)?, 0, KEYEVENTF::EXTENDEDKEY)],
        Part::Button(_) => return None,
    })
}
fn Translate(Event: &Event) -> Option<Vec<HwKbMouse>> {
    use co::MOUSEEVENTF;
    Some(vec![match *Event {
        Event::Press(Part) => return Change(Part, true),
        Event::Release(Part) => return Change(Part, false),
        Event::To(X, Y) => Mouse(
            MOUSEEVENTF::MOVE | MOUSEEVENTF::ABSOLUTE | MOUSEEVENTF::VIRTUALDESK,
            (X.into(), Y.into()),
            0,
        ),
        Event::By(X, Y) => Mouse(MOUSEEVENTF::MOVE, (X.into(), Y.into()), 0),
        Event::Wheel(Steps) => Mouse(MOUSEEVENTF::WHEEL, (0, 0), i32::from(Steps) * 120),
    }])
}

/// The level of rights a process runs with.
fn Level(Process: &HPROCESS) -> SysResult<Option<u32>> {
    let Token = Process.OpenProcessToken(co::TOKEN::QUERY)?;
    let TokenInfo::IntegrityLevel(Label) =
        Token.GetTokenInformation(co::TOKEN_INFORMATION_CLASS::IntegrityLevel)?
    else {
        return Ok(None);
    };
    let Name = Label.Label.Sid().map(|Sid| Sid.to_string());
    // S-1-16-8192 and the like.
    Ok(Name.and_then(|Name| Name.rsplit('-').next()?.parse().ok()))
}
/// Whether Windows keeps events of this process away from a window.
fn Above(Window: Option<HWND>) -> bool {
    let Some(Window) = Window else { return false };
    let (_, Process) = Window.GetWindowThreadProcessId();
    let Theirs = HPROCESS::OpenProcess(co::PROCESS::QUERY_LIMITED_INFORMATION, false, Process)
        .and_then(|Process| Level(&Process));
    match (Theirs, Level(&HPROCESS::GetCurrentProcess())) {
        (Ok(Theirs), Ok(Ours)) => Theirs > Ours,
        // The system hides the rights of a process that has more of them.
        (Err(co::ERROR::ACCESS_DENIED), _) => true,
        _ => false,
    }
}
/// Whether the person's own desktop is shown, rather than the lock screen or
/// a confirmation of the system.
pub fn Shown() -> bool {
    HDESK::OpenInputDesktop(None, false, co::DESKTOP_RIGHTS::READOBJECTS).is_ok() && !Curtain()
}
/// Whether the clock of the lock screen is in front. Until a person goes on to
/// sign in, it is a window on their own desktop.
fn Curtain() -> bool {
    let Front = HWND::GetForegroundWindow().and_then(|Window| {
        HPROCESS::OpenProcess(
            co::PROCESS::QUERY_LIMITED_INFORMATION,
            false,
            Window.GetWindowThreadProcessId().1,
        )
        .ok()?
        .QueryFullProcessImageName(co::PROCESS_NAME::WIN32)
        .ok()
    });
    Front.is_some_and(|Path| {
        Path.rsplit('\\')
            .next()
            .is_some_and(|Name| Name.eq_ignore_ascii_case("LockApp.exe"))
    })
}
struct Screen;
impl Screen {
    fn Allowed(Events: &[Event]) -> bool {
        let Under = || HWND::WindowFromPoint(GetCursorPos().ok()?);
        let Aimed =
            |Event: &Event| matches!(Event, Event::Press(Part::Button(_)) | Event::Wheel(_));
        Shown()
            && !Above(HWND::GetForegroundWindow())
            && !(Events.iter().any(Aimed) && Above(Under()))
    }
}
impl Desktop for Screen {
    fn Deliver(&mut self, Events: &[Event]) -> io::Result<()> {
        let Inputs: Vec<HwKbMouse> = Events
            .iter()
            .map(Translate)
            .collect::<Option<Vec<_>>>()
            .ok_or(ErrorKind::Unsupported)?
            .concat();
        if !Self::Allowed(Events) {
            return Err(ErrorKind::PermissionDenied.into());
        }
        match SendInput(&Inputs) {
            Ok(Count) if Count as usize == Inputs.len() => Ok(()),
            Ok(_) => Err(ErrorKind::WriteZero.into()),
            Err(co::ERROR::ACCESS_DENIED) => Err(ErrorKind::PermissionDenied.into()),
            Err(Cause) => Err(io::Error::from_raw_os_error(Cause.raw().cast_signed())),
        }
    }
    fn Defer(&mut self, Events: &[Event]) -> io::Result<()> {
        Myself()?
            .arg(Releaser)
            .arg(serde_json::to_string(Events)?)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(drop)
    }
}
/// Holds the keyboard and mouse for the node at the other end.
pub fn Own(Ms: &str, Works: bool) -> io::Result<()> {
    Hold(Ms, Works, || Ok(Screen))
}
/// Delivers the releases as soon as the person's desktop is back.
pub fn Release(Events: &str) -> io::Result<()> {
    let Events: Vec<Event> = serde_json::from_str(Events)?;
    if !Events
        .iter()
        .all(|Event| matches!(Event, Event::Release(_)))
    {
        return Err(ErrorKind::InvalidInput.into());
    }
    let Start = Instant::now();
    loop {
        match Screen.Deliver(&Events) {
            Err(Cause)
                if Cause.kind() == ErrorKind::PermissionDenied && Start.elapsed() < Patience =>
            {
                std::thread::sleep(Duration::from_millis(300));
            }
            Ended => return Ended,
        }
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn EveryNamedKeyHasAPlaceOnTheKeyboard() {
        for Code in 1..=255 {
            let Ok(Report) = crate::Keys::Code(Code) else {
                continue;
            };
            for Part in super::super::Parts(&Report) {
                assert!(Change(Part, true).is_some(), "{Code} {Part:?}");
            }
        }
    }
}
