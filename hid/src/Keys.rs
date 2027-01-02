//! Translate named and virtual keys to HID usages once, before issuing a chord.
use super::*;

#[derive(Clone, Copy)]
enum Key {
    Modifier(u8),
    Usage(u8),
    Consumer(u16),
}
fn Virtual(Code: u8) -> Result<Key> {
    use Key::*;
    Ok(match Code {
        8 => Usage(42),
        9 => Usage(43),
        13 => Usage(40),
        16 | 160 => Modifier(2),
        17 | 162 => Modifier(1),
        18 | 164 => Modifier(4),
        161 => Modifier(32),
        163 => Modifier(16),
        165 => Modifier(64),
        19 => Usage(72),
        20 => Usage(57),
        27 => Usage(41),
        32 => Usage(44),
        33 => Usage(75),
        34 => Usage(78),
        35 => Usage(77),
        36 => Usage(74),
        37 => Usage(80),
        38 => Usage(82),
        39 => Usage(79),
        40 => Usage(81),
        44 => Usage(70),
        45 => Usage(73),
        46 => Usage(76),
        48 => Usage(39),
        49..=57 => Usage(Code - 49 + 30),
        65..=90 => Usage(Code - 65 + 4),
        91 => Modifier(8),
        92 => Modifier(128),
        93 => Usage(101),
        96 => Usage(98),
        97..=105 => Usage(Code - 97 + 89),
        106 => Usage(85),
        107 => Usage(87),
        109 => Usage(86),
        110 => Usage(99),
        111 => Usage(84),
        112..=123 => Usage(Code - 112 + 58),
        124..=135 => Usage(Code - 124 + 104),
        144 => Usage(83),
        145 => Usage(71),
        166 => Consumer(0x224),
        172 => Consumer(0x223),
        173 => Consumer(0xe2),
        174 => Consumer(0xea),
        175 => Consumer(0xe9),
        176 => Consumer(0xb5),
        177 => Consumer(0xb6),
        179 => Consumer(0xcd),
        186 => Usage(51),
        187 => Usage(46),
        188 => Usage(54),
        189 => Usage(45),
        190 => Usage(55),
        191 => Usage(56),
        192 => Usage(53),
        219 => Usage(47),
        220 => Usage(49),
        221 => Usage(48),
        222 => Usage(52),
        _ => return Err(Invalid()),
    })
}
fn Named(Name: &str) -> Result<Key> {
    let Name = Name.to_ascii_uppercase();
    if Name.len() == 1 && Name.as_bytes()[0].is_ascii_alphanumeric() {
        return Virtual(Name.as_bytes()[0]);
    }
    if let Some(N) = Name
        .strip_prefix('F')
        .and_then(|S| S.parse::<u8>().ok())
        .filter(|N| (1..=24).contains(N))
    {
        return Virtual(111 + N);
    }
    if let Some(N) = Name
        .strip_prefix("NUM")
        .and_then(|S| S.parse::<u8>().ok())
        .filter(|N| *N <= 9)
    {
        return Virtual(96 + N);
    }
    Virtual(match Name.as_str() {
        "CTRL" | "CONTROL" | "LEFTCTRL" => 17,
        "RIGHTCTRL" => 163,
        "SHIFT" | "LEFTSHIFT" => 16,
        "RIGHTSHIFT" => 161,
        "ALT" | "OPTION" | "LEFTALT" => 18,
        "RIGHTALT" => 165,
        "WIN" | "WINDOWS" | "LEFTWIN" | "META" | "SUPER" | "CMD" => 91,
        "RIGHTWIN" => 92,
        "TAB" => 9,
        "SPACE" => 32,
        "ENTER" | "RETURN" => 13,
        "CAPSLOCK" => 20,
        "BACKSPACE" => 8,
        "ESC" | "ESCAPE" => 27,
        "INSERT" | "INS" => 45,
        "DELETE" | "DEL" => 46,
        "PAGEUP" | "PGUP" => 33,
        "PAGEDOWN" | "PGDN" => 34,
        "END" => 35,
        "HOME" | "KEYBOARDHOME" => 36,
        "LEFT" | "ARROWLEFT" => 37,
        "RIGHT" | "ARROWRIGHT" => 39,
        "UP" | "ARROWUP" => 38,
        "DOWN" | "ARROWDOWN" => 40,
        "NUMLOCK" => 144,
        "SCROLLLOCK" => 145,
        "PAUSE" => 19,
        "PRINTSCREEN" => 44,
        "APPS" | "MENU" => 93,
        "VOLUMEUP" => 175,
        "VOLUMEDOWN" => 174,
        "MUTE" => 173,
        "BACK" => 166,
        "BROWSERHOME" => 172,
        "PLAYPAUSE" => 179,
        "NEXTTRACK" => 176,
        "PREVIOUSTRACK" => 177,
        _ => return Err(Invalid()),
    })
}
fn Compose(Keys: impl IntoIterator<Item = Result<Key>>) -> Result<Report> {
    let mut Modifiers = 0;
    let mut Slots = [0; 6];
    let mut Count = 0;
    let mut Control = None;
    for Part in Keys {
        match Part? {
            Key::Modifier(Bit) if Modifiers & Bit == 0 => Modifiers |= Bit,
            Key::Usage(Value) if Count < 6 && !Slots.contains(&Value) => {
                Slots[Count] = Value;
                Count += 1;
            }
            Key::Consumer(Usage) if Control.is_none() => Control = Some(Usage),
            _ => return Err(Invalid()),
        }
    }
    match Control {
        Some(Usage) if Modifiers == 0 && Count == 0 => Ok(Report::Consumer { Usage }),
        None if Modifiers != 0 || Count > 0 => Ok(Report::Keyboard {
            Modifiers,
            Keys: Slots,
        }),
        _ => Err(Invalid()),
    }
}
pub fn Chord(Name: &str) -> Result<Report> {
    if Name.len() > 64 {
        return Err(Invalid());
    }
    Compose(Name.split('+').map(Named))
}
pub fn Code(Value: u8) -> Result<Report> {
    Compose([Virtual(Value)])
}
pub fn Ascii(Text: &str) -> Result<Vec<Report>> {
    if Text.is_empty() || Text.len() > 128 {
        return Err(Invalid());
    }
    const Plain: &[u8] = b"1234567890-=[]\\;'\x60,./ ";
    const Shifted: &[u8] = b"!@#$%^&*()_+{}|:\"~<>?";
    const Scan: &[u8] = &[
        30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 47, 48, 49, 51, 52, 53, 54, 55, 56, 44,
    ];
    Text.bytes()
        .map(|C| {
            let (Usage, Shift) = if C.is_ascii_alphabetic() {
                (C.to_ascii_lowercase() - b'a' + 4, C.is_ascii_uppercase())
            } else if let Some(Index) = Plain.iter().position(|B| *B == C) {
                (Scan[Index], false)
            } else if let Some(Index) = Shifted.iter().position(|B| *B == C) {
                (Scan[Index], true)
            } else {
                return Err(Invalid());
            };
            Ok(Report::Keyboard {
                Modifiers: if Shift { 2 } else { 0 },
                Keys: [Usage, 0, 0, 0, 0, 0],
            })
        })
        .collect()
}
#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn CombinationAndConsumerAreDifferentInterfaces() {
        assert_eq!(
            Chord("Ctrl+Shift+a").unwrap().Encode().unwrap().1,
            [3, 0, 4, 0, 0, 0, 0, 0]
        );
        assert_eq!(Chord("Back").unwrap().Encode().unwrap().1, [0x24, 2]);
        assert_eq!(
            Code(36).unwrap().Encode().unwrap().1,
            [0, 0, 74, 0, 0, 0, 0, 0]
        );
        // The key of the keyboard, not the home page of a browser.
        for Name in ["Home", "KeyboardHome"] {
            assert!(Chord(Name).unwrap() == Code(36).unwrap());
        }
        assert!(Chord("Control+Return").unwrap() == Chord("Ctrl+Enter").unwrap());
        for Invalid in ["Ctrl++A", "Ctrl+Ctrl", "Alt+BrowserHome", "UNKNOWN", "A+A"] {
            assert!(Chord(Invalid).is_err());
        }
    }
    #[test]
    fn TextIsFullyCheckedBeforeDelivery() {
        assert!(Ascii("incomplete🙂").is_err());
        assert!(Ascii("submit\r").is_err());
        assert_eq!(
            Ascii("Z?").unwrap()[1].Encode().unwrap().1,
            [2, 0, 56, 0, 0, 0, 0, 0]
        );
        assert_eq!(
            Ascii(&String::from_utf8((32..127).collect()).unwrap())
                .unwrap()
                .len(),
            95
        );
    }
}
