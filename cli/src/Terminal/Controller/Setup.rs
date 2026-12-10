//! The commands that set up the interface.
use super::*;
use crate::Present::{self, Detail, Text};
use crate::Registry::LANGUAGES;
use crate::Terminal::{
    Keys,
    Preferences::{COLOR_MODES, COLORS, Preferences, StatusLine},
    Vim::Vim,
};

impl App {
    /// Keeps changed preferences and takes them over.
    fn prefer(&mut self, preferences: Preferences) -> Result<()> {
        preferences.save(&self.directory)?;
        self.preferences = preferences;
        Ok(())
    }
    /// `/vim [on|off]`
    pub(super) fn vimCommand(&mut self, words: &[&str]) -> Result<()> {
        let vim = match words {
            [] => !self.preferences.vim,
            ["on"] => true,
            ["off"] => false,
            _ => return Err(Failure::new("terminal.command", "Usage: /vim [on|off]")),
        };
        self.prefer(Preferences {
            vim,
            ..self.preferences.clone()
        })?;
        self.vim = vim.then(Vim::default);
        self.notice = self.locale.t(if vim { M::TuiVimOn } else { M::TuiVimOff });
        Ok(())
    }
    /// `/color NAME`
    pub(super) fn colorCommand(&mut self, words: &[&str]) -> Result<()> {
        let [name] = words else {
            self.notice = COLORS.join("  ");
            return Ok(());
        };
        if !COLORS.contains(name) {
            return Err(Failure::new("terminal.color", COLORS.join(", ")));
        }
        self.prefer(Preferences {
            inputColor: (*name != COLORS[0]).then(|| (*name).to_owned()),
            ..self.preferences.clone()
        })
    }
    /// `/language [NAME]`
    pub(super) fn languageCommand(&mut self, words: &[&str]) -> Result<()> {
        let of = |name: &str| LANGUAGES.iter().position(|language| *language == name);
        match words {
            [] => self.dialog = Dialog::Language(of(self.locale.language).unwrap_or_default()),
            [name] | ["set", name] => {
                let index = of(name)
                    .ok_or_else(|| Failure::new("terminal.command", LANGUAGES.join(", ")))?;
                self.chooseLanguage(index);
            }
            _ => return Err(Failure::new("terminal.command", LANGUAGES.join(", "))),
        }
        Ok(())
    }
    pub(super) fn chooseLanguage(&mut self, index: usize) {
        self.locale = Locale::new(LANGUAGES[index]);
        self.invalidate();
        self.notice = self.locale.t(M::LanguageSaved);
    }
    /// `/color-mode [NAME]`
    pub(super) fn colorModeCommand(&mut self, words: &[&str]) -> Result<()> {
        let names = || COLOR_MODES.map(|mode| mode.0).join(", ");
        match words {
            [] => {
                let index = COLOR_MODES
                    .iter()
                    .position(|mode| mode.1 == self.preferences.colorMode);
                self.dialog = Dialog::ColorMode(index.unwrap_or_default());
            }
            [name] => {
                let index = COLOR_MODES
                    .iter()
                    .position(|mode| mode.0 == *name)
                    .ok_or_else(|| Failure::new("terminal.command", names()))?;
                self.chooseColorMode(index)?;
            }
            _ => return Err(Failure::new("terminal.command", names())),
        }
        Ok(())
    }
    pub(super) fn chooseColorMode(&mut self, index: usize) -> Result<()> {
        self.prefer(Preferences {
            colorMode: COLOR_MODES[index].1,
            ..self.preferences.clone()
        })?;
        self.depth = self.preferences.depth();
        Ok(())
    }
    /// `/statusline COMMAND` or `/statusline off`
    pub(super) fn statusLineCommand(&mut self, command: &str) -> Result<()> {
        if command.is_empty() {
            self.notice = match &self.preferences.statusLine {
                Some(command) => command.clone(),
                None => self.locale.t(M::TuiStatusLineNone),
            };
            return Ok(());
        }
        self.prefer(Preferences {
            statusLine: (command != "off").then(|| command.to_owned()),
            ..self.preferences.clone()
        })?;
        self.statusLine = StatusLine::default();
        Ok(())
    }
    /// `/keybindings`: the key map file, written with the present keys when there is none.
    pub(super) fn keysCommand(&mut self) -> Result<()> {
        let path = crate::Terminal::keysPath(&self.directory);
        if !path.is_file() {
            let parent = path.parent().expect("The key map is in a directory");
            std::fs::create_dir_all(parent).map_err(ioError)?;
            crate::Durable::ReplaceFile(&path, Keys::DEFAULTS.as_bytes()).map_err(ioError)?;
        }
        self.notice = self.locale.t(M::TuiKeysFile {
            path: &path.display().to_string(),
        });
        Ok(())
    }
    /// The folder of this computer that the Session shown works in.
    pub(super) fn workingFolder(&self) -> Option<String> {
        let folder = self.folder.as_ref()?;
        let here = match self.snapshot() {
            Some(snapshot) => snapshot["session"]["workspaceId"] == folder.id.as_str(),
            None => self.session.is_none(),
        };
        here.then(|| folder.path.clone())
    }
    /// Runs a command that works on the folder.
    pub(super) fn deskCommand(&mut self, folder: String, line: String) {
        let turns = crate::App::Desk::turns(self.snapshot());
        let host = self.host.clone();
        self.jobs.spawn(async move {
            let found = crate::App::Desk::run(&host, &folder, &line, &turns).await;
            let result = found.and_then(|found| {
                found.ok_or_else(|| {
                    Failure::new(
                        "skill.notFound",
                        "Skill is not available for user invocation in this Session",
                    )
                })
            });
            Reply {
                request: Request::Desk(line),
                result,
            }
        });
    }
    pub(super) fn deskReply(&mut self, line: &str, found: &Value) -> Result<()> {
        if let Some(message) = found["message"].as_str() {
            self.editor.replace(message.to_owned());
            return self.submit(false);
        }
        self.consumeCommand(line)?;
        let text = crate::App::Desk::page(&self.locale, &found["shown"]);
        self.openPage(line.to_owned(), text, None);
        Ok(())
    }
    fn openPage(&mut self, title: String, text: Text, told: Option<u64>) {
        self.page = Some(Page { title, text, told });
        self.dialog = Dialog::Page;
        self.dialogScroll = 0;
    }
    /// Asks for the statistics of the last 30 days, or of a year.
    pub(super) fn requestStatistics(&mut self, year: Option<i32>) -> Result<()> {
        let now = crate::UsageStatistics::now();
        let (from, until) = match year {
            Some(year) => crate::UsageStatistics::year(year, now)?,
            None => (now.saturating_sub(30 * crate::UsageStatistics::DAY), now),
        };
        let client = self.client.clone();
        self.jobs.spawn(async move {
            let result = crate::UsageStatistics::gather(&client, from, until)
                .await
                .map(|found| json!(found));
            Reply {
                request: Request::Statistics(year),
                result,
            }
        });
        Ok(())
    }
    pub(super) fn statisticsReply(&mut self, year: Option<i32>, value: Value) -> Result<()> {
        let found: crate::UsageStatistics::Statistics = crate::Wire::decode(&value)?;
        match year {
            Some(year) => {
                let told = found.review(&self.locale, year);
                self.openPage(self.locale.t(M::ReviewCommand), told, Some(self.tick));
            }
            None => {
                let text = found.text(&self.locale);
                self.openPage(self.locale.t(M::StatisticsCommand), text, None);
            }
        }
        Ok(())
    }
    pub(super) fn releaseNotesCommand(&mut self) {
        let mut text = Text::default();
        crate::Terminal::renderMarkdown(&mut text, crate::App::RELEASE_NOTES);
        self.openPage(self.locale.t(M::ReleaseNotes), text, None);
    }
    /// `/status`: this client, its Host and the selected Session.
    pub(super) fn statusCommand(&mut self) {
        let mut detail = Detail::default();
        detail
            .text(self.locale.t(M::ClientVersion), env!("CARGO_PKG_VERSION"))
            .text(self.locale.t(M::Server), &self.host);
        if let Some(snapshot) = self.snapshot() {
            let session = &snapshot["session"];
            let state = match self.activeRun().and_then(|run| run["state"].as_str()) {
                Some(state) => Present::state(&self.locale, state),
                None => vec![Present::plain(self.locale.t(M::TuiIdle))],
            };
            detail
                .text(
                    self.locale.t(M::StatusSession),
                    crate::Wire::optionalText(session, "id"),
                )
                .push(self.locale.t(M::StatusRun), state)
                .text(
                    self.locale.t(M::Recipe),
                    crate::Wire::optionalText(&session["recipe"], "id"),
                )
                .text(
                    self.locale.t(M::Workspace),
                    crate::Views::place(session).unwrap_or_default(),
                );
            if let Some(model) = snapshot["configSnapshot"]["binding"]["id"].as_str() {
                detail.text(self.locale.t(M::StatisticsModel), model);
            }
        }
        let mut text = Text::default();
        text.rows(detail.rows());
        self.openPage(self.locale.t(M::StatusCommand), text, None);
    }
    pub(super) fn refreshStatusLine(&mut self) {
        let Some(command) = self.preferences.statusLine.clone() else {
            return;
        };
        let session = self.session.clone();
        let workspace = self.snapshot().map(|value| value["session"].clone());
        let state = self.activeRun().map(|run| run["state"].clone());
        let host = self.host.clone();
        self.statusLine.refresh(&command, || {
            json!({"version":env!("CARGO_PKG_VERSION"),"host":host,"sessionId":session,
                "session":workspace,"runState":state})
        });
    }
}
