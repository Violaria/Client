//! Local workbench palettes. Child terminal cells and the sky use their own colours.
use crate::{
    Locale,
    Messages::Message as M,
    Present::{AccentColour, AccentEntry, Depth},
    Transport::{Failure, Result},
};
use ratatui::style::Color;
use serde::{Deserialize, Serialize};
use std::{fs, io::ErrorKind, path::Path};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Theme {
    #[default]
    Terminal,
    Armillary,
    ArmillaryDaylight,
    // The sky clock's other hours; the themes they replaced read as their nearest hour.
    #[serde(alias = "tokyo-night")]
    Twilight,
    #[serde(alias = "nord")]
    Aurora,
    #[serde(alias = "catppuccin-latte")]
    Dawn,
}

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub Text: Color,
    pub Background: Color,
    pub UserBackground: Color,
    pub UserText: Color,
    pub Accent: Color,
    pub Good: Color,
    pub Warn: Color,
    pub Bad: Color,
    pub Run: Color,
}

impl Palette {
    pub const Terminal: Self = Self {
        Text: Color::Reset,
        Background: Color::Reset,
        UserBackground: Color::Indexed(237),
        UserText: Color::Indexed(254),
        Accent: Color::Cyan,
        Good: Color::Green,
        Warn: Color::Yellow,
        Bad: Color::Red,
        Run: Color::Blue,
    };
}

type Swatch = (u32, u8);

/// The sky clock's three times of day for the Armillary theme: the Sun's
/// altitude in degrees from which each holds, its accent and its message
/// background, each with the 256-colour entry that plays its part.
const SkyKeys: [(f64, Swatch, Swatch); 3] = [
    // Night: silver blue.
    (-14.0, (0xb8c8e6, 153), (0x283044, 236)),
    // Twilight: dusk rose.
    (-4.0, (0xe09a80, 174), (0x3d2e30, 236)),
    // Day: gold.
    (12.0, (0xd2b377, 179), (0x3c3427, 236)),
];
/// Twilight holds up to this altitude, then turns toward day.
const TwilightEnds: f64 = 2.0;

/// The accent and message background of the Armillary theme with the Sun at
/// an altitude: a key's colours where it holds, blended between keys in true
/// colour, the nearest key's entries in 256 colours.
fn SkyColours(Altitude: f64, Depth: Depth) -> (Color, Color) {
    let [Night, Dusk, Day] = SkyKeys;
    let (From, To, Share) = if Altitude <= Night.0 {
        (Night, Night, 0.0)
    } else if Altitude < Dusk.0 {
        (Night, Dusk, (Altitude - Night.0) / (Dusk.0 - Night.0))
    } else if Altitude <= TwilightEnds {
        (Dusk, Dusk, 0.0)
    } else if Altitude < Day.0 {
        (
            Dusk,
            Day,
            (Altitude - TwilightEnds) / (Day.0 - TwilightEnds),
        )
    } else {
        (Day, Day, 0.0)
    };
    let Bytes = |Rgb: u32| {
        let [_, R, G, B] = Rgb.to_be_bytes();
        [R, G, B]
    };
    let Pick = |(FromRgb, FromIndex): Swatch, (ToRgb, ToIndex): Swatch| match Depth {
        Depth::Full => {
            let [R, G, B] = crate::Canvas::Mix(Bytes(FromRgb), Bytes(ToRgb), Share as f32);
            Color::Rgb(R, G, B)
        }
        Depth::Indexed if Share < 0.5 => Color::Indexed(FromIndex),
        Depth::Indexed => Color::Indexed(ToIndex),
    };
    (Pick(From.1, To.1), Pick(From.2, To.2))
}

impl Theme {
    pub const All: [Self; 6] = [
        Self::Terminal,
        Self::Armillary,
        Self::ArmillaryDaylight,
        Self::Twilight,
        Self::Aurora,
        Self::Dawn,
    ];
    pub fn Label(self, Locale: &Locale) -> String {
        match self {
            Self::Terminal => Locale.T(M::TuiThemeTerminal),
            Self::Armillary => "Armillary".into(),
            Self::ArmillaryDaylight => "Armillary Daylight".into(),
            Self::Twilight => "Twilight".into(),
            Self::Aurora => "Aurora".into(),
            Self::Dawn => "Dawn".into(),
        }
    }
    pub fn Load(Directory: &Path) -> Result<Self> {
        match fs::read(Directory.join("preferences/theme.json")) {
            Ok(Bytes) => serde_json::from_slice(&Bytes)
                .map_err(|Failure| Failure::New("File.SettingsInvalid", Failure.to_string())),
            Err(Failure) if Failure.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(Failure) => Err(super::IoError(Failure)),
        }
    }
    pub fn Save(self, Directory: &Path) -> Result<()> {
        fs::create_dir_all(Directory.join("preferences")).map_err(super::IoError)?;
        let Bytes = serde_json::to_vec(&self).map_err(super::IoError)?;
        crate::Durable::ReplaceFile(&Directory.join("preferences/theme.json"), &Bytes)
            .map_err(super::IoError)
    }
    /// The palette with the Sun at an altitude at the sky clock's location:
    /// the Armillary theme follows the time of day, the others hold.
    pub fn PaletteAt(self, Depth: Depth, Altitude: f64) -> Palette {
        let Fixed = self.Palette(Depth);
        if self != Self::Armillary {
            return Fixed;
        }
        let (Accent, UserBackground) = SkyColours(Altitude, Depth);
        Palette {
            Accent,
            UserBackground,
            ..Fixed
        }
    }
    pub fn Palette(self, Depth: Depth) -> Palette {
        let Color = |Rgb: u32, Index| {
            let [_, R, G, B] = Rgb.to_be_bytes();
            match Depth {
                Depth::Full => Color::Rgb(R, G, B),
                Depth::Indexed => Color::Indexed(Index),
            }
        };
        let Colors = match self {
            Self::Terminal => {
                return Palette {
                    UserBackground: Color(0x303b46, 237),
                    UserText: Color(0xe4e8ec, 254),
                    ..Palette::Terminal
                };
            }
            Self::Armillary => {
                return Palette {
                    UserBackground: Color(0x3c3427, 236),
                    UserText: Color(0xeee5d4, 254),
                    Accent: match Depth {
                        Depth::Full => {
                            Color::Rgb(AccentColour[0], AccentColour[1], AccentColour[2])
                        }
                        Depth::Indexed => Color::Indexed(AccentEntry),
                    },
                    Run: Color(0x7fa8ff, 111),
                    ..Palette::Terminal
                };
            }
            // Foreground, background, user background, focus, success, warning, error, work under way.
            // Navy ink and brass on warm paper, as the console's Armillary Daylight.
            Self::ArmillaryDaylight => [
                (0x18253d, 237),
                (0xfbf9f5, 231),
                (0xefe6d6, 230),
                (0x8a5c16, 94),
                (0x1a7349, 29),
                (0xa05400, 130),
                (0xba312c, 124),
                (0x3265af, 25),
            ],
            // Plum dusk with apricot and rose, as the console's Twilight.
            Self::Twilight => [
                (0xf6e9ee, 255),
                (0x24172a, 235),
                (0x3a2540, 237),
                (0xf6a982, 216),
                (0x8fd6a8, 115),
                (0xf4c870, 222),
                (0xff9a9a, 210),
                (0xaebcff, 147),
            ],
            // Polar night in blue-green with aurora green, as the console's Aurora.
            Self::Aurora => [
                (0xe4f7f3, 195),
                (0x061a1f, 233),
                (0x10313a, 23),
                (0x5ee3b0, 79),
                (0xb5e36b, 149),
                (0xf5c26b, 221),
                (0xff98aa, 211),
                (0x82bcff, 111),
            ],
            // First light: plum ink and coral on a pale warm page, as the console's Dawn.
            Self::Dawn => [
                (0x3d2533, 237),
                (0xfffaf8, 231),
                (0xf6e3e1, 224),
                (0xa63f28, 131),
                (0x2b7549, 29),
                (0x9c5206, 130),
                (0xb82c3b, 124),
                (0x3c5fb0, 61),
            ],
        };
        let [
            Text,
            Background,
            UserBackground,
            Accent,
            Good,
            Warn,
            Bad,
            Run,
        ] = Colors.map(|(Rgb, Index)| Color(Rgb, Index));
        Palette {
            Text,
            Background,
            UserBackground,
            UserText: Text,
            Accent,
            Good,
            Warn,
            Bad,
            Run,
        }
    }
}
