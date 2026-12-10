//! Local workbench palettes. Child terminal cells and the sky use their own colours.
use crate::{
    Locale,
    Messages::Message as M,
    Present::{ACCENT, ACCENT_ENTRY, Depth},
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
    pub text: Color,
    pub background: Color,
    pub userBackground: Color,
    pub userText: Color,
    pub accent: Color,
    pub good: Color,
    pub warn: Color,
    pub bad: Color,
}

impl Palette {
    pub const TERMINAL: Self = Self {
        text: Color::Reset,
        background: Color::Reset,
        userBackground: Color::Indexed(237),
        userText: Color::Indexed(254),
        accent: Color::Cyan,
        good: Color::Green,
        warn: Color::Yellow,
        bad: Color::Red,
    };
}

impl Theme {
    pub const ALL: [Self; 5] = [
        Self::Terminal,
        Self::Armillary,
        Self::Nord,
        Self::TokyoNight,
        Self::CatppuccinLatte,
    ];
    pub fn label(self, locale: &Locale) -> String {
        match self {
            Self::Terminal => locale.t(M::TuiThemeTerminal),
            Self::Armillary => "Armillary".into(),
            Self::Nord => "Nord".into(),
            Self::TokyoNight => "Tokyo Night".into(),
            Self::CatppuccinLatte => "Catppuccin Latte".into(),
        }
    }
    pub fn load(directory: &Path) -> Result<Self> {
        match fs::read(directory.join("preferences/theme.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|err| Failure::new("file.settingsInvalid", err.to_string())),
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(super::ioError(err)),
        }
    }
    pub fn save(self, directory: &Path) -> Result<()> {
        fs::create_dir_all(directory.join("preferences")).map_err(super::ioError)?;
        let bytes = serde_json::to_vec(&self).map_err(super::ioError)?;
        crate::Durable::ReplaceFile(&directory.join("preferences/theme.json"), &bytes)
            .map_err(super::ioError)
    }
    pub fn palette(self, depth: Depth) -> Palette {
        let color = |rgb: u32, index| {
            let [_, r, g, b] = rgb.to_be_bytes();
            match depth {
                Depth::Full => Color::Rgb(r, g, b),
                Depth::Indexed => Color::Indexed(index),
            }
        };
        let colors = match self {
            Self::Terminal => {
                return Palette {
                    userBackground: color(0x303b46, 237),
                    userText: color(0xe4e8ec, 254),
                    ..Palette::TERMINAL
                };
            }
            Self::Armillary => {
                return Palette {
                    userBackground: color(0x3c3427, 236),
                    userText: color(0xeee5d4, 254),
                    accent: match depth {
                        Depth::Full => Color::Rgb(ACCENT[0], ACCENT[1], ACCENT[2]),
                        Depth::Indexed => Color::Indexed(ACCENT_ENTRY),
                    },
                    ..Palette::TERMINAL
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
        let [text, background, userBackground, accent, good, warn, bad] =
            colors.map(|(rgb, index)| color(rgb, index));
        Palette {
            text,
            background,
            userBackground,
            userText: text,
            accent,
            good,
            warn,
            bad,
        }
    }
}
