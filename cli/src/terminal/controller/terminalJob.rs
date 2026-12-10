use super::*;
use crate::terminalJob::{self as model, intent, screen::Screen};

pub(crate) struct Panel {
    pub session: String,
    fromJob: bool,
    pub job: String,
    pub epoch: u64,
    parser: Option<Box<Screen>>,
    pub screen: vt100::Screen,
    pub view: Option<armillaryProtocol::PtyView>,
    pub incomplete: bool,
    pub editor: Editor,
    pub revision: u64,
    pub pending: bool,
    pub busy: bool,
    pub stopped: bool,
    pub fault: String,
    pub viewport: Rect,
    due: Instant,
    acknowledged: u64,
    observer: Option<tokio::task::AbortHandle>,
}
impl Drop for Panel {
    fn drop(&mut self) {
        if let Some(observer) = &self.observer {
            observer.abort();
        }
    }
}
impl Panel {
    pub fn waitingForObservation(&self) -> bool {
        match &self.view {
            None => true,
            Some(view) => {
                view.appliedSequence
                    .parse::<u64>()
                    .expect("Validated sequence")
                    < self.acknowledged
            }
        }
    }
}

pub(super) enum TerminalReply {
    Observed {
        epoch: u64,
        parser: Option<Box<Screen>>,
        pending: Option<bool>,
    },
    Changed {
        epoch: u64,
        revision: Option<u64>,
        pending: Option<bool>,
    },
}
impl App {
    pub(super) fn openTerminal(&mut self, job: String) -> Result<()> {
        let session = self.selectedSession()?;
        self.terminalEpoch = self.terminalEpoch.wrapping_add(1);
        let parser = Box::<Screen>::default();
        self.terminalJob = Some(Panel {
            fromJob: matches!(self.dialog, Dialog::Job) && self.taskId.as_deref() == Some(&job),
            session,
            job,
            epoch: self.terminalEpoch,
            screen: parser.screen().clone(),
            parser: Some(parser),
            view: None,
            incomplete: false,
            editor: Editor::default(),
            revision: 0,
            pending: true,
            busy: false,
            stopped: false,
            fault: String::new(),
            viewport: Rect::default(),
            due: Instant::now(),
            acknowledged: 0,
            observer: None,
        });
        self.dialog = Dialog::Terminal;
        self.refreshTerminal();
        Ok(())
    }
    pub(super) fn refreshTerminal(&mut self) {
        if !matches!(self.dialog, Dialog::Terminal) {
            return;
        }
        let Some(panel) = &mut self.terminalJob else {
            return;
        };
        if panel.stopped || panel.busy || panel.due > Instant::now() {
            return;
        }
        let Some(mut parser) = panel.parser.take() else {
            return;
        };
        let (session, job, scope, epoch) = (
            panel.session.clone(),
            panel.job.clone(),
            self.scope.clone(),
            panel.epoch,
        );
        let initial = panel.view.is_none();
        let client = self.client.clone();
        panel.observer = Some(self.jobs.spawn(async move {
            let result = client
                .request(Command::Job(JobCommand::Observe {
                    session: session.clone(),
                    id: job.clone(),
                    after: parser.cursor(),
                }))
                .await;
            let parsed = tokio::task::spawn_blocking(move || {
                let pending = if initial {
                    intent::open(&scope, &session, &job)
                        .and_then(|journal| journal.pending())
                        .map(|p| Some(p.is_some()))
                } else {
                    Ok(None)
                };
                let result = result
                    .and_then(|value| parser.accept(&value, &session, &job).map(|()| Value::Null));
                let known = pending.as_ref().ok().copied().flatten();
                (parser, result.and(pending.map(|_| Value::Null)), known)
            })
            .await;
            let (parser, result, pending) = match parsed {
                Ok((parser, result, pending)) => (Some(parser), result, pending),
                Err(error) => (
                    None,
                    Err(Failure::new("connection.task", error.to_string())),
                    None,
                ),
            };
            Reply {
                request: Request::Terminal(TerminalReply::Observed {
                    epoch,
                    parser,
                    pending,
                }),
                result,
            }
        }));
    }
    fn mutateTerminal(&mut self, operation: Option<Value>, clear: bool) -> Result<()> {
        let panel = self.terminalJob.as_mut().ok_or_else(model::identity)?;
        if panel.busy {
            return Ok(());
        }
        let next = if let Some(operation) = operation {
            if panel.pending {
                return Err(Failure::new(
                    "submission.pending",
                    "Retry the original terminal operation",
                ));
            }
            let view = panel.view.as_ref().ok_or_else(model::identity)?;
            if panel.stopped
                || view
                    .appliedSequence
                    .parse::<u64>()
                    .map_err(|_| model::identity())?
                    < panel.acknowledged
            {
                return Err(Failure::new(
                    "job.interactionConflict",
                    "Refresh the terminal before sending",
                ));
            }
            Some(intent::Mutation {
                identity: view.identity.clone(),
                request: model::request(view, operation)?,
            })
        } else {
            None
        };
        panel.busy = true;
        panel.fault.clear();
        let revision = clear.then_some(panel.revision);
        let (session, job, scope, epoch) = (
            panel.session.clone(),
            panel.job.clone(),
            self.scope.clone(),
            panel.epoch,
        );
        let client = self.client.clone();
        self.jobs.spawn(async move {
            let result =
                intent::deliver(client, scope.clone(), session.clone(), job.clone(), next).await;
            let pending = tokio::task::spawn_blocking(move || {
                intent::open(&scope, &session, &job)?
                    .pending()
                    .map(|p| p.is_some())
            })
            .await;
            let pending = pending
                .map_err(|error| Failure::new("submission.storage", error.to_string()))
                .and_then(|p| p);
            let known = pending.as_ref().ok().copied();
            let result = pending.and(result);
            Reply {
                request: Request::Terminal(TerminalReply::Changed {
                    epoch,
                    revision,
                    pending: known,
                }),
                result,
            }
        });
        Ok(())
    }
    pub(super) fn terminalReply(
        &mut self,
        request: TerminalReply,
        result: Result<Value>,
    ) -> Result<()> {
        let epoch = match &request {
            TerminalReply::Observed { epoch, .. } | TerminalReply::Changed { epoch, .. } => *epoch,
        };
        let Some(panel) = &mut self.terminalJob else {
            return Ok(());
        };
        if panel.epoch != epoch
            || !matches!(self.dialog, Dialog::Terminal)
            || self.session.as_deref() != Some(&panel.session)
        {
            return Ok(());
        }
        match request {
            TerminalReply::Observed {
                parser, pending, ..
            } => {
                panel.observer = None;
                if let Some(parser) = &parser {
                    panel.screen = parser.screen().clone();
                    panel.view = parser.view.clone();
                    panel.incomplete = parser.incomplete;
                    panel.stopped = panel
                        .view
                        .as_ref()
                        .is_some_and(|view| view.state != armillaryProtocol::PtyState::Running);
                }
                panel.parser = parser;
                if let Some(pending) = pending {
                    panel.pending = pending;
                }
                panel.due = Instant::now()
                    + Duration::from_millis(armillaryProtocol::LIMIT_TERMINAL_POLL_MILLISECONDS);
            }
            TerminalReply::Changed {
                revision, pending, ..
            } => {
                panel.busy = false;
                // A journal read failure is shown below and blocks replacement.
                panel.pending = pending != Some(false);
                if let Ok(value) = &result {
                    panel.acknowledged = value["value"]["appliedSequence"]
                        .as_str()
                        .and_then(|sequence| sequence.parse().ok())
                        .ok_or_else(model::identity)?;
                    if revision == Some(panel.revision) {
                        panel.editor.replace(String::new());
                        panel.revision = panel.revision.wrapping_add(1);
                    }
                    panel.due = Instant::now();
                }
            }
        }
        if let Err(error) = result {
            panel.stopped = true;
            panel.fault = format!("{} [{}]", self.locale.error(&error, &self.host), error.code);
        }
        Ok(())
    }
    pub(super) fn terminalPaste(&mut self, text: &str) -> Result<()> {
        let panel = self.terminalJob.as_mut().ok_or_else(model::identity)?;
        if !panel.editor.insert(text) {
            return Err(Failure::new("terminal.limit", "Paste too large"));
        }
        panel.revision = panel.revision.wrapping_add(1);
        Ok(())
    }
    pub(super) fn terminalKey(&mut self, key: KeyEvent) -> Result<bool> {
        if key.code == KeyCode::Esc && key.modifiers.is_empty() {
            self.dialog = if self.terminalJob.as_ref().is_some_and(|panel| panel.fromJob) {
                Dialog::Job
            } else {
                Dialog::None
            };
            self.terminalJob = None;
            return Ok(false);
        }
        if matches!(key.code, KeyCode::F(_)) && !key.modifiers.is_empty() {
            return Ok(false);
        }
        let pasted = self.pasteUntil.is_some_and(|until| until > Instant::now());
        let panel = self.terminalJob.as_mut().ok_or_else(model::identity)?;
        let operation = match key.code {
            KeyCode::F(2) => {
                panel.stopped = false;
                panel.fault.clear();
                panel.due = Instant::now();
                self.refreshTerminal();
                return Ok(false);
            }
            KeyCode::F(3) if !pasted => {
                self.mutateTerminal(None, false)?;
                return Ok(false);
            }
            KeyCode::F(4) if !pasted => Some((
                json!({"kind":"resize","size":{"rows":u64::from(panel.viewport.height).clamp(1, armillaryProtocol::LIMIT_PTY_DIMENSION),"columns":u64::from(panel.viewport.width).clamp(1, armillaryProtocol::LIMIT_PTY_DIMENSION)}}),
                false,
            )),
            KeyCode::Char('c') if !pasted && key.modifiers == KeyModifiers::CONTROL => {
                Some((model::inputBytes(&[3])?, false))
            }
            KeyCode::F(6) if !pasted => Some((model::inputBytes(&[4])?, false)),
            KeyCode::F(7) if !pasted => Some((model::inputBytes(&[27])?, false)),
            KeyCode::F(8) if !pasted => Some((model::inputBytes(&[9])?, false)),
            KeyCode::F(10) if !pasted => Some((model::inputBytes(&[13])?, false)),
            KeyCode::Enter if !pasted && key.modifiers == KeyModifiers::ALT => {
                Some((model::input(&panel.editor.buffer.text, false)?, true))
            }
            _ if !pasted && self.keys.action(key) == Some(Action::Send) => {
                Some((model::input(&panel.editor.buffer.text, true)?, true))
            }
            _ => None,
        };
        if let Some((operation, clear)) = operation {
            self.mutateTerminal(Some(operation), clear)?;
            return Ok(false);
        }
        let panel = self.terminalJob.as_mut().ok_or_else(model::identity)?;
        match key.code {
            KeyCode::Char(character)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                self.terminalPaste(&character.to_string())?;
            }
            _ if self.keys.action(key) == Some(Action::Newline) => {
                self.terminalPaste("\n")?;
            }
            KeyCode::Left => panel.editor.left(),
            KeyCode::Right => panel.editor.right(),
            KeyCode::Home => panel.editor.home(),
            KeyCode::End => panel.editor.end(),
            KeyCode::Up => panel.editor.vertical(false, panel.viewport.width as usize),
            KeyCode::Down => panel.editor.vertical(true, panel.viewport.width as usize),
            KeyCode::Backspace => {
                panel.editor.backspace();
                panel.revision = panel.revision.wrapping_add(1);
            }
            KeyCode::Delete => {
                panel.editor.delete();
                panel.revision = panel.revision.wrapping_add(1);
            }
            _ => {}
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn terminalPasteViewportAndStaleRepliesCannotMutateJobsOrConversationDrafts() {
        let directory = tempfile::tempdir().unwrap();
        let token = directory.path().join("token");
        std::fs::write(&token, "fixture").unwrap();
        std::fs::set_permissions(&token, std::os::unix::fs::PermissionsExt::from_mode(0o600))
            .unwrap();
        for language in ["en", "zh-Hans", "la"] {
            let client = ClientPort::remote("http://127.0.0.1:1", &token)
                .await
                .unwrap();
            let mut app = App::newIn(
                client,
                language,
                "host:actor",
                "fixture",
                Keys::load(None).unwrap(),
                directory.path().join(language),
                Some("s"),
            )
            .unwrap();
            app.editor.insert("conversation 草稿");
            let before = app.editor.buffer.clone();
            app.openTerminal("job-a".into()).unwrap();
            let epoch = app.terminalEpoch;
            app.terminalPaste("中文 e\u{301}").unwrap();
            app.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT))
                .unwrap();
            assert_eq!(
                app.terminalJob.as_ref().unwrap().editor.buffer.text,
                "中文 e\u{301}\n"
            );
            assert_eq!(app.jobs.len(), 1);
            for (width, height) in [(120, 40), (8, 5), (40, 15)] {
                let mut terminal =
                    ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height))
                        .unwrap();
                terminal
                    .draw(|frame| crate::terminal::view::draw(frame, &mut app))
                    .unwrap();
                assert_eq!(app.editor.buffer, before);
                assert_eq!(app.jobs.len(), 1);
            }
            app.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
                .unwrap();
            app.openTerminal("job-b".into()).unwrap();
            app.terminalReply(
                TerminalReply::Changed {
                    epoch,
                    revision: Some(0),
                    pending: Some(false),
                },
                Err(Failure::new("protocol.identity", "stale fault")),
            )
            .unwrap();
            let panel = app.terminalJob.as_ref().unwrap();
            assert_eq!(panel.job, "job-b");
            assert!(panel.fault.is_empty());
            assert!(panel.pending);
            assert_eq!(app.editor.buffer, before);
        }
    }
}
