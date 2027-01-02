//! Where the desktop of a Linux computer is, and what its two kinds share.
use super::{Hold, Portal, ScanCode, Wayland, X11};
use std::{
    collections::VecDeque,
    io::{self, ErrorKind},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::Command,
};

/// The desktop of the signed-in person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    X11 {
        Display: String,
        /// The file that opens it.
        Authority: Option<PathBuf>,
    },
    Wayland(PathBuf),
}
impl Place {
    /// What the environment tells. A Wayland desktop runs an X11 server as
    /// well, which shows and takes nothing but its own few windows.
    fn Read(Value: impl Fn(&str) -> Option<String>) -> Option<Self> {
        let Given = |Name: &str| Value(Name).filter(|Text| !Text.is_empty());
        if let Some(Name) = Given("WAYLAND_DISPLAY") {
            let Folder = Given("XDG_RUNTIME_DIR")?;
            return Some(Self::Wayland(Path::new(&Folder).join(Name)));
        }
        let Home = || Given("HOME").map(|Home| Path::new(&Home).join(".Xauthority"));
        Some(Self::X11 {
            Display: Given("DISPLAY")?,
            Authority: Given("XAUTHORITY").map(PathBuf::from).or_else(Home),
        })
    }
    /// A service starts before the desktop does, and asks the system later.
    pub fn Find() -> Option<Self> {
        let Own = |Name: &str| std::env::var(Name).ok();
        if Own("DISPLAY").or_else(|| Own("WAYLAND_DISPLAY")).is_some() {
            return Self::Read(Own);
        }
        let Told = Asked("systemctl", &["--user", "show-environment"])?;
        Self::Read(|Name| {
            Told.lines()
                .find_map(|Line| Line.strip_prefix(Name)?.strip_prefix('='))
                .map(String::from)
                .or_else(|| Own(Name).filter(|_| Name == "HOME"))
        })
    }
    /// The kind of desktop, when it takes input from programs.
    pub fn Title(&self) -> Option<&'static str> {
        match self {
            Self::X11 { .. } => Some("X11"),
            Self::Wayland(Socket) => Wayland::Able(Socket).then_some("Wayland"),
        }
    }
}
/// What a program of the system answers.
fn Asked(Program: &str, Arguments: &[&str]) -> Option<String> {
    let Output = Command::new(Program).args(Arguments).output().ok()?;
    Output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&Output.stdout).into_owned())
}
/// Whether the desktop takes input. Its lock screen belongs to the person.
pub fn Shown() -> bool {
    let Covered = match Place::Find() {
        Some(Place::X11 { Display, Authority }) => X11::Connect(&Display, Authority.as_deref())
            .and_then(|(Server, Root)| X11::Covered(&Server, Root)),
        Some(Place::Wayland(_)) => Ok(Guarded()),
        None => return false,
    };
    // A desktop that answers nothing takes nothing either.
    Covered.is_ok_and(|Covered| !Covered) && !Locked()
}
/// The lock screens of desktops such as labwc and Sway. They tell nobody, and
/// the desktop has no question for it, but each runs as long as it locks.
const Lockers: [&str; 4] = ["swaylock", "gtklock", "hyprlock", "waylock"];
/// Whether the person's own lock screen runs.
pub(super) fn Guarded() -> bool {
    let Own = rustix::process::getuid().as_raw();
    let Listed = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    Listed
        .filter(|Entry| Entry.metadata().is_ok_and(|Seen| Seen.uid() == Own))
        .filter_map(|Entry| std::fs::read_to_string(Entry.path().join("comm")).ok())
        .any(|Name| Lockers.contains(&Name.trim_end()))
}
fn Locked() -> bool {
    let Session = std::env::var("USER").ok().and_then(|Name| {
        Asked(
            "loginctl",
            &["show-user", &Name, "--property=Display", "--value"],
        )
    });
    Session
        .filter(|Id| !Id.trim().is_empty())
        .and_then(|Id| {
            Asked(
                "loginctl",
                &[
                    "show-session",
                    Id.trim(),
                    "--property=LockedHint",
                    "--value",
                ],
            )
        })
        .is_some_and(|Hint| Hint.trim() == "yes")
}

/// X11 numbers the keys of a Linux keyboard from here on.
pub const First: u8 = 8;
/// The number Linux gives a key, from its HID usage.
pub fn Key(Usage: u8) -> Option<u8> {
    let Code = match (Usage, ScanCode(Usage)?) {
        (72, _) => 119,
        (104..=115, _) => Usage + 79,
        (_, Code @ 0..=0x58) => Code as u8,
        (_, 0x11c) => 96,
        (_, 0x11d) => 97,
        (_, 0x135) => 98,
        (_, 0x137) => 99,
        (_, 0x138) => 100,
        (_, Code @ 0x147..=0x149) => (Code - 0x147) as u8 + 102,
        (_, 0x14b) => 105,
        (_, 0x14d) => 106,
        (_, Code @ 0x14f..=0x153) => (Code - 0x14f) as u8 + 107,
        (_, 0x145) => 69,
        (_, Code @ 0x15b..=0x15d) => (Code - 0x15b) as u8 + 125,
        _ => return None,
    };
    Some(First + Code)
}
pub fn Control(Usage: u16) -> Option<u8> {
    Some(
        First
            + match Usage {
                0xe2 => 113,
                0xea => 114,
                0xe9 => 115,
                0xb5 => 163,
                0xb6 => 165,
                0xcd => 164,
                0x224 => 158,
                0x223 => 172,
                _ => return None,
            },
    )
}

/// Keys without a place in the layout, which take one character at a time.
/// Programs read the layout when they get to a key, so each keeps its
/// character while the others are in turn.
pub(super) struct Spare(VecDeque<(u8, Option<char>)>);
pub(super) const Turns: usize = 8;
impl Spare {
    pub(super) fn New(Codes: impl Iterator<Item = u8>) -> Self {
        Self(Codes.take(Turns).map(|Code| (Code, None)).collect())
    }
    /// The key of a character, and whether the layout has to change for it.
    pub(super) fn Take(&mut self, Letter: char) -> Option<(u8, bool)> {
        let Known = |(_, Held): &&(u8, Option<char>)| *Held == Some(Letter);
        if let Some((Code, _)) = self.0.iter().find(Known) {
            return Some((*Code, false));
        }
        let (Code, _) = self.0.pop_front()?;
        self.0.push_back((Code, Some(Letter)));
        Some((Code, true))
    }
    pub(super) fn Used(&self) -> impl Iterator<Item = (u8, char)> {
        self.0
            .iter()
            .filter_map(|(Code, Letter)| Some((*Code, (*Letter)?)))
    }
}

/// Holds the keyboard and mouse for the node at the other end.
pub fn Own(Ms: &str, Works: bool) -> io::Result<()> {
    if let Some(Door) = std::env::var_os(Portal::DoorName) {
        return Hold(Ms, Works, || Portal::Screen::Open(Path::new(&Door)));
    }
    match Place::Find().ok_or(ErrorKind::NotConnected)? {
        Place::X11 { Display, Authority } => Hold(Ms, Works, || {
            X11::Screen::Open(&Display, Authority.as_deref())
        }),
        Place::Wayland(Socket) => Hold(Ms, Works, || Wayland::Screen::Open(&Socket)),
    }
}

#[cfg(test)]
mod Tests {
    use super::{super::Part, *};

    #[test]
    fn EveryNamedKeyHasAPlaceOnTheKeyboard() {
        for Code in 1..=255 {
            let Ok(Report) = crate::Keys::Code(Code) else {
                continue;
            };
            for Part in super::super::Parts(&Report) {
                let Found = match Part {
                    Part::Key(Usage) => Key(Usage),
                    Part::Control(Usage) => Control(Usage),
                    _ => None,
                };
                assert!(Found.is_some(), "{Code} {Part:?}");
            }
        }
        // A, F13, right Alt, the left arrow, Insert, Delete and Pause.
        let Codes = [4, 104, 230, 80, 73, 76, 72].map(|Usage| Key(Usage).map(|Code| Code - First));
        assert_eq!(Codes, [30, 183, 100, 105, 110, 111, 119].map(Some));
    }
    #[test]
    fn TheDesktopIsToldByTheEnvironment() {
        let Told = |Pairs: &'static [(&str, &str)]| {
            Place::Read(|Name| {
                let Found = Pairs.iter().find(|(Key, _)| *Key == Name)?;
                Some(Found.1.to_owned())
            })
        };
        assert_eq!(
            Told(&[
                ("DISPLAY", ":0"),
                ("WAYLAND_DISPLAY", "wayland-0"),
                ("XDG_RUNTIME_DIR", "/run/user/1000")
            ]),
            Some(Place::Wayland("/run/user/1000/wayland-0".into()))
        );
        assert_eq!(
            Told(&[("DISPLAY", ":0"), ("HOME", "/home/one")]),
            Some(Place::X11 {
                Display: ":0".into(),
                Authority: Some("/home/one/.Xauthority".into())
            })
        );
        assert_eq!(Told(&[("HOME", "/home/one")]), None);
    }
    #[test]
    fn ACharacterKeepsItsKeyWhileTheOthersAreInTurn() {
        let mut Keys = Spare::New(100..200);
        for (Order, Letter) in ('a'..='h').enumerate() {
            assert_eq!(Keys.Take(Letter), Some((100 + Order as u8, true)));
        }
        assert_eq!(Keys.Take('b'), Some((101, false)));
        assert_eq!(Keys.Take('z'), Some((100, true)));
        assert_eq!(Keys.Used().count(), Turns);
    }
}
