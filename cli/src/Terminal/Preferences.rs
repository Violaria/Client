//! How the operator set up the message input and the last line of the interface.
use super::IoError;
use crate::Present::Depth;
use crate::Transport::{Failure, Result};
use ratatui::style::Color;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

/// The items the terminal window title can show.
pub const TitleItems: [&str; 4] = ["Session", "Folder", "State", "Host"];
pub const Colors: [&str; 7] = [
    "Default", "red", "green", "yellow", "blue", "magenta", "cyan",
];
/// The choices of the colour mode, in the order its dialog lists them.
pub const ColorModes: [(&str, Option<Depth>); 3] = [
    ("Auto", None),
    ("TrueColor", Some(Depth::Full)),
    ("256", Some(Depth::Indexed)),
];
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    /// Whether the message input takes Vim keys.
    pub Vim: bool,
    /// The color of the message input, one of `Colors`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub InputColor: Option<String>,
    /// The colours drawn; without one the terminal decides.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ColorMode: Option<Depth>,
    /// The command whose output is the last line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub StatusLine: Option<String>,
    /// What the terminal window title shows, items of `TitleItems` in order;
    /// empty leaves the title to the terminal.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub Title: Vec<String>,
}
impl Preferences {
    fn Path(Directory: &Path) -> PathBuf {
        Directory.join("preferences/terminal.json")
    }
    pub fn Load(Directory: &Path) -> Result<Self> {
        match fs::read(Self::Path(Directory)) {
            Ok(Bytes) => serde_json::from_slice(&Bytes)
                .map_err(|Error| Failure::New("File.SettingsInvalid", Error.to_string())),
            Err(Error) if Error.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(Error) => Err(IoError(Error)),
        }
    }
    pub fn Save(&self, Directory: &Path) -> Result<()> {
        fs::create_dir_all(Directory.join("preferences")).map_err(IoError)?;
        let Bytes = serde_json::to_vec(self).map_err(IoError)?;
        crate::Durable::ReplaceFile(&Self::Path(Directory), &Bytes).map_err(IoError)
    }
    /// The colours to draw.
    pub fn Depth(&self) -> Depth {
        match self.ColorMode {
            Some(Explicit) => Explicit,
            // Automatic colour mode follows terminal detection.
            None => Depth::Detected(),
        }
    }
    pub fn Color(&self) -> Option<Color> {
        Some(match self.InputColor.as_deref()? {
            "red" => Color::Red,
            "green" => Color::Green,
            "yellow" => Color::Yellow,
            "blue" => Color::Blue,
            "magenta" => Color::Magenta,
            "cyan" => Color::Cyan,
            _ => return None,
        })
    }
}

/// How often the status command runs, and how long it may take.
const Interval: Duration = Duration::from_secs(5);
use ArmillaryClientCore::Platform::StatusLine as Output;
/// The last line of the interface, as the operator's command prints it.
#[derive(Default)]
pub struct StatusLine {
    pub Text: String,
    Running: Option<oneshot::Receiver<io::Result<String>>>,
    Started: Option<Instant>,
}
impl StatusLine {
    /// Takes the output of the command that ran and starts it again when it is time.
    pub fn Refresh(&mut self, Command: &str, Input: impl FnOnce() -> Value) {
        if let Some(Running) = &mut self.Running {
            match Running.try_recv() {
                Ok(Result) => {
                    self.Text = match Result {
                        Ok(Text) => Text,
                        Err(Error) => Error.to_string(),
                    };
                    self.Running = None;
                }
                Err(oneshot::error::TryRecvError::Empty) => return,
                Err(oneshot::error::TryRecvError::Closed) => self.Running = None,
            }
        }
        if self.Started.is_some_and(|At| At.elapsed() < Interval) {
            return;
        }
        self.Started = Some(Instant::now());
        let (Sender, Receiver) = oneshot::channel();
        self.Running = Some(Receiver);
        let (Command, Input) = (Command.to_owned(), Input().to_string());
        tokio::spawn(async move {
            let Result = match tokio::time::timeout(Interval, Output(&Command, &Input)).await {
                Ok(Result) => Result,
                Err(_) => Err(io::Error::other("The status command took too long")),
            };
            // The interface may have closed meanwhile.
            Sender.send(Result).ok();
        });
    }
}
#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn SavedPreferencesAreReadBack() {
        let Directory = tempfile::tempdir().unwrap();
        assert_eq!(
            Preferences::Load(Directory.path()).unwrap(),
            Preferences::default()
        );
        let Saved = Preferences {
            ColorMode: None,
            Vim: true,
            InputColor: Some("cyan".into()),
            StatusLine: Some("Date".into()),
            Title: vec!["Session".into(), "State".into()],
        };
        Saved.Save(Directory.path()).unwrap();
        let Read = Preferences::Load(Directory.path()).unwrap();
        assert_eq!(Read, Saved);
        assert_eq!(Read.Color(), Some(Color::Cyan));
    }
    #[cfg(unix)]
    #[tokio::test]
    async fn StatusCommandReadsTheSessionAndPrintsOneLine() {
        assert_eq!(
            Output("cat; echo; echo second", r#"{"version":"1"}"#)
                .await
                .unwrap(),
            r#"{"version":"1"}"#
        );
        assert_eq!(Output("true", "{}").await.unwrap(), "");
    }
}
