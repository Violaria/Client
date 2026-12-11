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
    Nord,
    TokyoNight,
    CatppuccinLatte,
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
    };
}

impl Theme {
    pub const All: [Self; 5] = [
        Self::Terminal,
        Self::Armillary,
        Self::Nord,
        Self::TokyoNight,
        Self::CatppuccinLatte,
    ];
    pub fn Label(self, Locale: &Locale) -> String {
        match self {
            Self::Terminal => Locale.T(M::TuiThemeTerminal),
            Self::Armillary => "Armillary".into(),
            Self::Nord => "Nord".into(),
            Self::TokyoNight => "Tokyo Night".into(),
            Self::CatppuccinLatte => "Catppuccin Latte".into(),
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
                    ..Palette::Terminal
                };
            }
            // Foreground, background, user background, focus, success, warning, error.
            Self::Nord => [
                (0xe5e9f0, 255),
                (0x2e3440, 237),
                (0x434c5e, 239),
                (0x88c0d0, 110),
                (0xa3be8c, 144),
                (0xebcb8b, 186),
                (0xbf616a, 131),
            ],
            Self::TokyoNight => [
                (0xc0caf5, 153),
                (0x1a1b26, 234),
                (0x303449, 237),
                (0xbb9af7, 141),
                (0x9ece6a, 149),
                (0xe0af68, 179),
                (0xf7768e, 210),
            ],
            Self::CatppuccinLatte => [
                (0x4c4f69, 240),
                (0xeff1f5, 255),
                (0xdbe2ef, 253),
                (0x1e66f5, 27),
                (0x407d02, 64),
                (0x975800, 94),
                (0xd20f39, 161),
            ],
        };
        let [Text, Background, UserBackground, Accent, Good, Warn, Bad] =
            Colors.map(|(Rgb, Index)| Color(Rgb, Index));
        Palette {
            Text,
            Background,
            UserBackground,
            UserText: Text,
            Accent,
            Good,
            Warn,
            Bad,
        }
    }
}
