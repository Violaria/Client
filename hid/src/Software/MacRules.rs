//! What macOS leaves to the program that sends its input: the numbers of the
//! keys, what counts as a double click, and whether the screen is locked.
use std::time::{Duration, Instant};

const None: u16 = 0xffff;
/// The numbers of the keys from HID usage 4 on, as on an American keyboard.
const Codes: [u16; 108] = [
    // A to Z.
    0x00, 0x0b, 0x08, 0x02, 0x0e, 0x03, 0x05, 0x04, 0x22, 0x26, 0x28, 0x25, 0x2e, 0x2d, 0x1f, 0x23,
    0x0c, 0x0f, 0x01, 0x11, 0x20, 0x09, 0x0d, 0x07, 0x10, 0x06, // 1 to 9 and 0.
    0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1a, 0x1c, 0x19, 0x1d,
    // Return, Escape, Backspace, Tab, Space and the signs.
    0x24, 0x35, 0x33, 0x30, 0x31, 0x1b, 0x18, 0x21, 0x1e, 0x2a, 0x2a, 0x29, 0x27, 0x32, 0x2b, 0x2f,
    0x2c, 0x39, // F1 to F12.
    0x7a, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6d, 0x67, 0x6f,
    // Print Screen, Scroll Lock and Pause are F13 to F15 here, Insert is Help.
    0x69, 0x6b, 0x71, 0x72, 0x73, 0x74, 0x75, 0x77, 0x79, // Right, Left, Down and Up.
    0x7c, 0x7b, 0x7d, 0x7e, // The keypad, from Num Lock to the point.
    0x47, 0x4b, 0x43, 0x4e, 0x45, 0x4c, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5b, 0x5c, 0x52,
    0x41, // The extra key of European keyboards, Menu, Power, and = of the keypad.
    0x0a, 0x6e, None, 0x51, // F13 to F20.
    0x69, 0x6b, 0x71, 0x6a, 0x40, 0x4f, 0x50, 0x5a,
];
/// Control, Shift, Option and Command, on the left and on the right.
const Modifiers: [u16; 8] = [0x3b, 0x38, 0x3a, 0x37, 0x3e, 0x3c, 0x3d, 0x36];
pub(super) fn Code(Usage: u8) -> Option<u16> {
    let Code = match Usage {
        super::Modifier.. => Modifiers.get(usize::from(Usage - super::Modifier)),
        _ => Codes.get(usize::from(Usage.checked_sub(4)?)),
    };
    Code.copied().filter(|Code| *Code != None)
}

/// A program is told how many clicks in a row a press belongs to.
#[derive(Default)]
pub(super) struct Clicks {
    Last: Option<(u8, (f64, f64), Instant)>,
    Count: i64,
}
const Interval: Duration = Duration::from_millis(500);
/// How far apart two clicks of one may lie.
const Near: f64 = 5.0;
impl Clicks {
    pub(super) fn Press(&mut self, Button: u8, At: (f64, f64), Now: Instant) -> i64 {
        let Again = self.Last.is_some_and(|(Prior, Place, Then)| {
            Prior == Button
                && Now.duration_since(Then) < Interval
                && (Place.0 - At.0).abs() < Near
                && (Place.1 - At.1).abs() < Near
        });
        self.Count = if Again { self.Count + 1 } else { 1 };
        self.Last = Some((Button, At, Now));
        self.Count
    }
    /// The release belongs to the same click as the press.
    pub(super) fn Release(&self) -> i64 {
        self.Count.max(1)
    }
}

/// Reads the answer of `ioreg` about the session in front.
pub(super) fn Locked(Registry: &str) -> bool {
    let Yes = |Name: &str| {
        Registry
            .split(Name)
            .skip(1)
            .any(|Rest| Rest.trim_start_matches(['"', ' ', '=']).starts_with("Yes"))
    };
    Yes("IOConsoleLocked") || Yes("CGSSessionScreenIsLocked")
}

#[cfg(test)]
mod Tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn EveryNamedKeyHasItsOwnNumber() {
        for (Name, Number) in [
            ("A", 0x00),
            ("Z", 0x06),
            ("0", 0x1d),
            ("Enter", 0x24),
            ("F12", 0x6f),
            ("Delete", 0x75),
            ("Up", 0x7e),
        ] {
            let Report = crate::Keys::Chord(Name).unwrap();
            let [super::super::Part::Key(Usage)] = super::super::Parts(&Report)[..] else {
                panic!("{Name}");
            };
            assert_eq!(Code(Usage), Some(Number), "{Name}");
        }
        let Plain: Vec<u16> = (4..=99).filter_map(Code).collect();
        // The key next to Return has one number under two usages.
        assert_eq!(Plain.iter().collect::<BTreeSet<_>>().len(), Plain.len() - 1);
        assert_eq!(
            [Code(224), Code(227), Code(231)],
            [Some(0x3b), Some(0x37), Some(0x36)]
        );
        assert_eq!(
            [Code(0), Code(102), Code(200), Code(232)],
            [Option::None; 4]
        );
    }
    #[test]
    fn TwoQuickClicksAtOnePlaceAreADoubleClick() {
        let (mut Clicks, Start) = (Clicks::default(), Instant::now());
        let After = |Ms| Start + Duration::from_millis(Ms);
        assert_eq!(Clicks.Press(0, (9.0, 9.0), Start), 1);
        assert_eq!(Clicks.Press(0, (11.0, 8.0), After(120)), 2);
        assert_eq!(Clicks.Release(), 2);
        assert_eq!(Clicks.Press(1, (11.0, 8.0), After(200)), 1);
        assert_eq!(Clicks.Press(1, (40.0, 8.0), After(300)), 1);
        assert_eq!(Clicks.Press(1, (40.0, 8.0), After(900)), 1);
    }
    #[test]
    fn TheRegistryTellsWhetherTheScreenIsLocked() {
        assert!(!Locked(r#"  "IOConsoleLocked" = No"#));
        assert!(Locked(r#"  "IOConsoleLocked" = Yes"#));
        let Users = |Value| {
            format!(
                r#""IOConsoleUsers" = ({{"CGSSessionScreenIsLocked"={Value},"kCGSSessionOnConsoleKey"=Yes}})"#
            )
        };
        assert!(Locked(&Users("Yes")));
        assert!(!Locked(&Users("No")));
    }
}
