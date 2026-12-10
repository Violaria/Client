//! Taking the text of the Session out of the terminal.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::io::Write;

/// The longest text sent to the terminal's clipboard.
const CLIPBOARD: usize = 64 * 1024;
impl App {
    /// `/copy [N]`: the newest reply, or the one N back.
    pub(super) fn copyCommand(&mut self, words: &[&str]) -> Result<()> {
        let number = match words {
            [] => Some(1),
            [number] => number.parse().ok(),
            _ => None,
        }
        .ok_or_else(|| Failure::new("terminal.command", "Usage: /copy [N]"))?;
        self.selectedSession()?;
        let text = self
            .snapshot()
            .and_then(|snapshot| crate::Transcript::reply(snapshot, number))
            .ok_or_else(|| Failure::new("terminal.copy", "The Session has no such reply"))?;
        // A terminal may keep its clipboard from programs, so the text is also kept in a file.
        let path = self.directory.join("copied.md");
        crate::Durable::ReplaceFile(&path, text.as_bytes()).map_err(super::super::ioError)?;
        let path = path.display().to_string();
        if text.len() > CLIPBOARD {
            self.notice = self.locale.t(M::CopySaved { path: &path });
            return Ok(());
        }
        let mut output = std::io::stdout();
        write!(output, "\x1b]52;c;{}\x07", STANDARD.encode(&text))
            .and_then(|()| output.flush())
            .map_err(super::super::ioError)?;
        self.notice = self.locale.t(M::CopySent { path: &path });
        Ok(())
    }
    /// `/export [FILE]`: what was said in the Session, as Markdown.
    pub(super) fn exportCommand(&mut self, file: &str) -> Result<()> {
        let session = self.selectedSession()?;
        let snapshot = self
            .snapshot()
            .ok_or_else(|| Failure::new("terminal.session", "The Session is not loaded"))?;
        let text = crate::Transcript::markdown(snapshot, &self.locale);
        let name = if file.is_empty() {
            format!("armillary-{}.md", crate::Present::shortId(&session))
        } else {
            file.to_owned()
        };
        let path = std::path::absolute(name).map_err(super::super::ioError)?;
        crate::Transcript::save(&path, &text)?;
        self.notice = self.locale.t(M::ExportSaved {
            path: &path.display().to_string(),
        });
        Ok(())
    }
}
