//! How the operator set up the message input and the last line of the interface.
use super::ioError;
use crate::Present::Depth;
use crate::Transport::{Failure, Result};
use ratatui::style::Color;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    sync::oneshot,
};

pub const COLORS: [&str; 7] = [
    "default", "red", "green", "yellow", "blue", "magenta", "cyan",
];
/// The choices of the colour mode, in the order its dialog lists them.
pub const COLOR_MODES: [(&str, Option<Depth>); 3] = [
    ("auto", None),
    ("truecolor", Some(Depth::Full)),
    ("256", Some(Depth::Indexed)),
];
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Preferences {
    /// Whether the message input takes Vim keys.
    pub vim: bool,
    /// The color of the message input, one of `COLORS`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inputColor: Option<String>,
    /// The colours drawn; without one the terminal decides.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colorMode: Option<Depth>,
    /// The command whose output is the last line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub statusLine: Option<String>,
}
impl Preferences {
    fn path(directory: &Path) -> PathBuf {
        directory.join("preferences/terminal.json")
    }
    pub fn load(directory: &Path) -> Result<Self> {
        match fs::read(Self::path(directory)) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|error| Failure::new("file.settingsInvalid", error.to_string())),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(ioError(error)),
        }
    }
    pub fn save(&self, directory: &Path) -> Result<()> {
        fs::create_dir_all(directory.join("preferences")).map_err(ioError)?;
        let bytes = serde_json::to_vec(self).map_err(ioError)?;
        crate::Durable::ReplaceFile(&Self::path(directory), &bytes).map_err(ioError)
    }
    /// The colours to draw.
    pub fn depth(&self) -> Depth {
        self.colorMode.unwrap_or_else(Depth::detected)
    }
    pub fn color(&self) -> Option<Color> {
        Some(match self.inputColor.as_deref()? {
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
const INTERVAL: Duration = Duration::from_secs(5);
/// The output read of it.
const OUTPUT: u64 = 4096;
/// The last line of the interface, as the operator's command prints it.
#[derive(Default)]
pub struct StatusLine {
    pub text: String,
    running: Option<oneshot::Receiver<io::Result<String>>>,
    started: Option<Instant>,
}
impl StatusLine {
    /// Takes the output of the command that ran and starts it again when it is time.
    pub fn refresh(&mut self, command: &str, input: impl FnOnce() -> Value) {
        if let Some(running) = &mut self.running {
            match running.try_recv() {
                Ok(result) => {
                    self.text = match result {
                        Ok(text) => text,
                        Err(error) => error.to_string(),
                    };
                    self.running = None;
                }
                Err(oneshot::error::TryRecvError::Empty) => return,
                Err(oneshot::error::TryRecvError::Closed) => self.running = None,
            }
        }
        if self.started.is_some_and(|at| at.elapsed() < INTERVAL) {
            return;
        }
        self.started = Some(Instant::now());
        let (sender, receiver) = oneshot::channel();
        self.running = Some(receiver);
        let (command, input) = (command.to_owned(), input().to_string());
        tokio::spawn(async move {
            let result = match tokio::time::timeout(INTERVAL, output(&command, &input)).await {
                Ok(result) => result,
                Err(_) => Err(io::Error::other("The status command took too long")),
            };
            // The interface may have closed meanwhile.
            sender.send(result).ok();
        });
    }
}
/// The first line a shell command prints when it reads `input`.
async fn output(command: &str, input: &str) -> io::Result<String> {
    let (shell, flag) = if cfg!(windows) {
        ("cmd", "/C")
    } else {
        ("sh", "-c")
    };
    let mut child = Command::new(shell)
        .args([flag, command])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        // A command need not read its input.
        match stdin.write_all(input.as_bytes()).await {
            Err(error) if error.kind() != ErrorKind::BrokenPipe => return Err(error),
            _ => {}
        }
    }
    let mut bytes = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        stdout.take(OUTPUT).read_to_end(&mut bytes).await?;
    }
    let text = String::from_utf8_lossy(&bytes);
    Ok(match text.lines().next() {
        Some(line) => line.to_owned(),
        None => String::new(),
    })
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn savedPreferencesAreReadBack() {
        let directory = tempfile::tempdir().unwrap();
        assert_eq!(
            Preferences::load(directory.path()).unwrap(),
            Preferences::default()
        );
        let saved = Preferences {
            colorMode: None,
            vim: true,
            inputColor: Some("cyan".into()),
            statusLine: Some("date".into()),
        };
        saved.save(directory.path()).unwrap();
        let read = Preferences::load(directory.path()).unwrap();
        assert_eq!(read, saved);
        assert_eq!(read.color(), Some(Color::Cyan));
    }
    #[cfg(unix)]
    #[tokio::test]
    async fn statusCommandReadsTheSessionAndPrintsOneLine() {
        assert_eq!(
            output("cat; echo; echo second", r#"{"version":"1"}"#)
                .await
                .unwrap(),
            r#"{"version":"1"}"#
        );
        assert_eq!(output("true", "{}").await.unwrap(), "");
    }
}
