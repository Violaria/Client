//! Taking the text of the Session out of the terminal.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::io::Write;

/// The longest text sent to the terminal's clipboard.
const Clipboard: usize = 64 * 1024;
impl App {
    /// `/copy [N]`: the newest reply, or the one N back.
    pub(super) fn CopyCommand(&mut self, Words: &[&str]) -> Result<()> {
        let Number = match Words {
            [] => Some(1),
            [Number] => Number.parse().ok(),
            _ => None,
        }
        .ok_or_else(|| Failure::New("Terminal.Command", "Usage: /copy [N]"))?;
        self.SelectedSession()?;
        let Text = self
            .Snapshot()
            .and_then(|Snapshot| crate::Transcript::Reply(Snapshot, Number))
            .ok_or_else(|| Failure::New("Terminal.Copy", "The Session has no such reply"))?;
        // A terminal may keep its clipboard from programs, so the text is also kept in a file.
        let Path = self.Directory.join("copied.md");
        crate::Durable::ReplaceFile(&Path, Text.as_bytes()).map_err(super::super::IoError)?;
        let Path = Path.display().to_string();
        if Text.len() > Clipboard {
            self.Notice = self.Locale.T(M::CopySaved { Path: &Path });
            return Ok(());
        }
        let mut Output = std::io::stdout();
        write!(Output, "\x1b]52;c;{}\x07", STANDARD.encode(&Text))
            .and_then(|()| Output.flush())
            .map_err(super::super::IoError)?;
        self.Notice = self.Locale.T(M::CopySent { Path: &Path });
        Ok(())
    }
    /// `/export [FILE]`: what was said in the Session, as Markdown.
    pub(super) fn ExportCommand(&mut self, File: &str) -> Result<()> {
        let Session = self.SelectedSession()?;
        let Snapshot = self
            .Snapshot()
            .ok_or_else(|| Failure::New("Terminal.Session", "The Session is not loaded"))?;
        let Text = crate::Transcript::Markdown(Snapshot, &self.Locale);
        let Name = if File.is_empty() {
            format!("armillary-{}.md", crate::Present::ShortId(&Session))
        } else {
            File.to_owned()
        };
        let Path = std::path::absolute(Name).map_err(super::super::IoError)?;
        crate::Transcript::Save(&Path, &Text)?;
        self.Notice = self.Locale.T(M::ExportSaved {
            Path: &Path.display().to_string(),
        });
        Ok(())
    }
}
