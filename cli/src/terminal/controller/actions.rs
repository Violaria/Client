use super::*;
use crate::terminal::theme::Theme;

// Result of matching editor text against the terminal command grammar.
pub(super) enum Handled {
    Clear,
    Keep,
    Unmatched,
}
impl App {
    pub(super) fn submit(&mut self, retry: bool) -> Result<()> {
        if retry
            && let Some(session) = &self.session
            && self.candidatePending(session)?
        {
            return self.mutateCandidate(None);
        }
        if retry
            && let Some(session) = &self.session
            && self.agentPending(session)?
        {
            return self.mutateAgent(None);
        }
        if retry
            && let Some(session) = &self.session
            && self.cronPending(session)?
        {
            return self.createCron(None);
        }
        if retry
            && let Some(session) = &self.session
            && self.inputPending(session)?
        {
            return self.queueInput(armillaryProtocol::InputPriority::Next, None);
        }
        if !retry && self.activeRun().is_some() {
            let input = self.editor.buffer.text.clone();
            if input.trim().is_empty() {
                return Ok(());
            }
            return self.queueInput(armillaryProtocol::InputPriority::Next, Some(input));
        }
        if self.session.is_none() && self.folder.is_some() {
            let message = self.editor.buffer.text.clone();
            self.openCreation();
            self.firstMessage = Some(message).filter(|text| !text.trim().is_empty());
            return Ok(());
        }
        let session = self
            .session
            .clone()
            .ok_or_else(|| Failure::new("argument.session", "Select a session"))?;
        self.persist()?;
        let submission = Submission::open(&stateDirectory()?, &self.scope, &session)?;
        let pending = if retry {
            submission
                .pending()?
                .ok_or_else(|| Failure::new("submission.empty", "No pending submission"))?
        } else {
            let input = self.editor.buffer.text.clone();
            if input.trim().is_empty() {
                return Ok(());
            }
            let attemptOf = self
                .snapshot()
                .and_then(|snapshot| snapshot["runs"].as_array()?.last())
                .filter(|run| run["state"] == "interrupted")
                .and_then(|run| run["id"].as_str())
                .map(String::from);
            let mut request =
                crate::app::submission::runRequest(input, attemptOf, self.snapshot())?;
            request.attachments = self.takeAttachments(&session);
            submission.prepare(request, None)?
        };
        let original = self.editor.buffer.text.clone();
        let mut next = self.draft.clone();
        let history = crate::context::draft(&pending.request);
        if next.history.last() != Some(&history) {
            next.history.push(history);
            if next.history.len() > 100 {
                next.history.remove(0);
            }
        }
        self.store.save(&next)?;
        self.draft = next;
        self.historyIndex = None;
        self.pending = true;
        let client = self.client.clone();
        let clearIf = if retry {
            crate::context::draft(&pending.request)
        } else {
            original
        };
        self.jobs.spawn(async move {
            Reply {
                request: Request::Submit(session, clearIf),
                result: submission.submit(&client, &pending).await,
            }
        });
        Ok(())
    }
    /// Imports a file into the selected Session for its next message.
    /// The window in force for the selected Session, from its latest reading.
    fn compactionWindowNotice(&self) -> String {
        use crate::compactionWindow::label;
        let reading = self
            .snapshot()
            .and_then(|snapshot| snapshot["contextMeasurement"].get("compaction"))
            .and_then(|value| {
                serde_json::from_value::<armillaryProtocol::ContextCompactionReading>(value.clone())
                    .ok()
            });
        if let Some(reading) = reading {
            return self.locale.t(M::AutocompactShow {
                window: &label(reading.windowTokens),
                source: &self
                    .locale
                    .t(crate::compactionWindow::sourceMessage(&reading.source)),
                trigger: &label(reading.triggerTokens),
            });
        }
        match crate::compactionWindow::pin() {
            Some(pin) => self.locale.t(M::AutocompactPinned {
                window: &label(pin.tokens),
                source: &self
                    .locale
                    .t(crate::compactionWindow::pinMessage(&pin.source)),
            }),
            None => self.locale.t(M::AutocompactUnknown),
        }
    }
    /// Saves `value` (or `auto`) as the user's window for the model of the latest reading.
    fn saveCompactionWindow(&mut self, value: &str) -> Result<()> {
        let binding = self
            .snapshot()
            .and_then(|snapshot| snapshot["contextMeasurement"]["binding"]["id"].as_str())
            .map(str::to_owned)
            .ok_or_else(|| {
                Failure::new("autocompact.model", self.locale.t(M::AutocompactNoModel))
            })?;
        let tokens = if value.eq_ignore_ascii_case("auto") {
            None
        } else {
            Some(crate::compactionWindow::fromCommand(value).ok_or_else(|| {
                Failure::new(
                    "argument.compactionWindow",
                    self.locale.t(M::AutocompactInvalid { value }),
                )
            })?)
        };
        let client = self.client.clone();
        let model = binding.clone();
        self.jobs.spawn(async move {
            let result = async {
                let current: armillaryProtocol::CompactionSettings = crate::wire::decode(
                    &client
                        .request(Command::Host(HostCommand::CompactionSettings))
                        .await?,
                )?;
                let mut models = current.models.clone();
                match tokens {
                    Some(tokens) => {
                        models.insert(model.clone(), tokens);
                    }
                    None => {
                        models.remove(&model);
                    }
                }
                client
                    .request(Command::Host(HostCommand::PublishCompactionSettings(
                        armillaryProtocol::CompactionSettingsUpdate {
                            expectedVersion: current.version,
                            autoCompactWindow: current.autoCompactWindow,
                            models,
                            idleCompaction: current.idleCompaction,
                        },
                    )))
                    .await
            }
            .await;
            Reply {
                result,
                request: Request::CompactionWindow(binding, tokens),
            }
        });
        Ok(())
    }
    fn attach(&mut self, path: &str) -> Result<()> {
        let session = self
            .session
            .clone()
            .ok_or_else(|| Failure::new("argument.session", "Select a session"))?;
        let path = std::path::Path::new(path.trim().trim_matches('"'));
        let bytes = std::fs::read(path)
            .map_err(|error| Failure::new("argument.file", error.to_string()))?;
        if bytes.len() as u64 > armillaryProtocol::LIMIT_MEDIA_ATTACHMENT_BYTES {
            return Err(Failure::new(
                "attachment.limit",
                "Media attachment exceeds its byte limit",
            ));
        }
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        self.notice = self.locale.t(M::AttachUploading { name: &name });
        let client = self.client.clone();
        self.jobs.spawn(async move {
            Reply {
                result: client
                    .importSessionAttachment(&session, bytes)
                    .await
                    .map(|reference| serde_json::json!(reference)),
                request: Request::Attached(session, name),
            }
        });
        Ok(())
    }
    /// The file names staged for the selected Session's next message.
    fn stagedNames(&self) -> String {
        self.attachments
            .iter()
            .filter(|(owner, _, _)| Some(owner) == self.session.as_ref())
            .map(|(_, name, _)| name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }
    /// Takes the attachments staged for `session`, for the message being sent.
    pub(super) fn takeAttachments(&mut self, session: &str) -> Option<Vec<String>> {
        let mut taken = Vec::new();
        self.attachments.retain(|(owner, _, reference)| {
            if owner == session {
                taken.push(reference.id.clone());
                false
            } else {
                true
            }
        });
        (!taken.is_empty()).then_some(taken)
    }
    pub(super) fn command(&mut self) -> Result<bool> {
        let text = self.editor.buffer.text.trim().to_string();
        self.commandText(&text)
    }
    pub(super) fn commandText(&mut self, text: &str) -> Result<bool> {
        if self.candidateTextCommand(text)?
            || self.researchTextCommand(text)?
            || self.mcpTextCommand(text)?
            || self.modelEditorCommand(text)?
            || self.gatewayTextCommand(text)?
            || self.agentTextCommand(text)?
        {
            return Ok(false);
        }
        let args: Vec<_> = text.split_whitespace().collect();
        let handled = match args.as_slice() {
            ["/help"] => {
                self.dialog = Dialog::Help;
                self.dialogScroll = 0;
                Handled::Clear
            }
            ["/hooks"] => {
                self.dialog = Dialog::Hooks;
                self.dialogScroll = 0;
                self.hooksView = None;
                self.notice = self.locale.t(M::HookPending);
                self.spawn(Request::Hooks, Command::Host(HostCommand::Hooks));
                Handled::Clear
            }
            ["/workbench", "split", "right"] => {
                self.workbenchKey(KeyEvent::from(KeyCode::Char('%')))?;
                Handled::Clear
            }
            ["/workbench", "split", "down"] => {
                self.workbenchKey(KeyEvent::from(KeyCode::Char('"')))?;
                Handled::Clear
            }

            ["/rename", ..] => {
                let name = remainder(text, &["/rename"]);
                let name = (!name.is_empty()).then(|| name.to_owned());
                if name.is_none() {
                    self.notice = self.locale.t(M::SessionNaming);
                }
                self.relabel(move |client, session| async move {
                    crate::sessionLabels::rename(&client, session, name).await
                })?;
                Handled::Clear
            }
            ["/tag", tags @ ..] => {
                let tags = tags
                    .iter()
                    .map(|tag| tag.trim_start_matches('#').to_owned())
                    .collect();
                self.relabel(move |client, session| async move {
                    crate::sessionLabels::tag(&client, session, tags).await
                })?;
                Handled::Clear
            }
            ["/fork", ..] => {
                self.forkSession(remainder(text, &["/fork"]).to_owned())?;
                Handled::Clear
            }
            ["/copy", words @ ..] => {
                self.copyCommand(words)?;
                Handled::Clear
            }
            ["/stats"] => {
                self.requestStatistics(None)?;
                Handled::Clear
            }
            ["/release-notes"] => {
                self.releaseNotesCommand();
                Handled::Clear
            }
            ["/status"] => {
                self.statusCommand();
                Handled::Clear
            }
            ["/think-back" | "/thinkback-play"] => {
                self.requestStatistics(Some(crate::statistics::thisYear()))?;
                Handled::Clear
            }
            ["/vim", words @ ..] => {
                self.vimCommand(words)?;
                Handled::Clear
            }
            ["/color", words @ ..] => {
                self.colorCommand(words)?;
                Handled::Clear
            }
            ["/statusline", ..] => {
                self.statusLineCommand(remainder(text, &["/statusline"]))?;
                Handled::Clear
            }
            ["/keybindings"] => {
                self.keysCommand()?;
                Handled::Clear
            }
            ["/export", ..] => {
                self.exportCommand(remainder(text, &["/export"]))?;
                Handled::Clear
            }
            ["/assistant"] => self.sessionCommand(&["list"])?,
            ["/assistant", id] => self.sessionCommand(&["select", id])?,
            ["/workflows"] => {
                self.selectedSession()?;
                self.openTasks();
                Handled::Clear
            }
            ["/workflows", args @ ..] => self.workflowCommand(args)?,
            ["/proactive"] => self.cronTextCommand(text, &["list"])?,
            ["/proactive", "stop", id] => self.cronTextCommand(text, &["delete", id])?,
            ["/proactive", interval, _prompt, ..] => {
                let minutes = interval
                    .strip_suffix('m')
                    .and_then(|s| s.parse::<u64>().ok())
                    .filter(|n| *n > 0 && *n <= 60 && 60 % n == 0)
                    .ok_or_else(|| {
                        Failure::new(
                            "argument.interval",
                            "Use a minute interval that divides an hour, such as 5m",
                        )
                    })?;
                let cron = if minutes == 60 {
                    "0 * * * *".to_string()
                } else {
                    format!("*/{minutes} * * * *")
                };
                let request = armillaryProtocol::SessionCronRequest {
                    cron,
                    prompt: remainder(text, &["/proactive", interval]).into(),
                    timezone: "UTC".into(),
                    recurring: Some(true),
                    durable: Some(false),
                    fold: None,
                    expiresAtUnixMs: None,
                    skill: None,
                };
                self.createCron(Some(request))?;
                Handled::Keep
            }
            ["/quit"] => return Ok(true),
            ["/settings"] => {
                self.openSettings()?;
                Handled::Clear
            }
            ["/set", ..] => self.setCommand(text)?,
            ["/permissions", words @ ..] => self.permissionsCommand(words),
            ["/resolve", words @ ..] => self.resolveCommand(text, words),
            ["/approve", words @ ..] => self.approveCommand(words)?,
            ["/plan"] => self.approveCommand(&["plan"])?,
            ["/instructions", ..] => self.instructionsCommand(text)?,
            ["/autocompact"] => {
                self.notice = self.compactionWindowNotice();
                Handled::Clear
            }
            ["/autocompact", value] => {
                self.saveCompactionWindow(value)?;
                Handled::Clear
            }
            ["/attach"] => {
                let names = self.stagedNames();
                self.notice = if names.is_empty() {
                    self.locale.t(M::AttachNone)
                } else {
                    self.locale.t(M::AttachList { names: &names })
                };
                Handled::Clear
            }
            ["/attach", ..] => {
                self.attach(remainder(text, &["/attach"]))?;
                Handled::Clear
            }
            ["/detach"] => {
                let session = self.session.clone();
                self.attachments
                    .retain(|(owner, _, _)| Some(owner) != session.as_ref());
                self.notice = self.locale.t(M::AttachCleared);
                Handled::Clear
            }
            ["/session", "create"] => {
                self.openCreation();
                Handled::Clear
            }
            ["/session", rest @ ..] => self.sessionCommand(rest)?,
            ["/run", rest @ ..] => self.runCommand(rest)?,
            ["/language", words @ ..] => {
                self.languageCommand(words)?;
                Handled::Clear
            }
            ["/color-mode", words @ ..] => {
                self.colorModeCommand(words)?;
                Handled::Clear
            }
            ["/skill", "list"] => {
                self.dialog = Dialog::Skills;
                self.dialogScroll = 0;
                Handled::Clear
            }
            ["/capability", "list"] => {
                self.openCapabilities()?;
                Handled::Clear
            }
            ["/theme"] => {
                let index = Theme::ALL
                    .iter()
                    .position(|theme| *theme == self.theme)
                    .expect("Listed theme");
                self.dialog = Dialog::Theme(index);
                self.dialogScroll = 0;
                Handled::Clear
            }
            ["/menu"] => {
                self.openMenu();
                Handled::Clear
            }
            ["/job", rest @ ..] => {
                self.selectedSession()?;
                self.jobCommand(rest)?
            }
            ["/worktree", rest @ ..] => self.worktreeCommand(rest)?,
            ["/workflow", rest @ ..] => self.workflowCommand(rest)?,
            ["/cron", rest @ ..] => self.cronTextCommand(text, rest)?,
            ["/input", rest @ ..] => self.inputTextCommand(text, rest)?,
            [
                "/workbench" | "/theme" | "/skill" | "/capability" | "/help" | "/quit",
                ..,
            ] => return Err(Failure::new("terminal.command", "Invalid terminal command")),
            _ => Handled::Unmatched,
        };
        match handled {
            Handled::Clear => {
                self.consumeCommand(text)?;
            }
            Handled::Keep => {}
            Handled::Unmatched => {
                if args.first() != Some(&"/compact")
                    && let Err(error) = crate::skills::input(text.to_owned(), self.snapshot())
                {
                    let Some(folder) = self.workingFolder() else {
                        return Err(error);
                    };
                    if text.split_whitespace().next() == Some("/rewind")
                        && self.activeRun().is_some()
                    {
                        self.notice = self.locale.t(M::DeskRunning);
                        return Ok(false);
                    }
                    self.deskCommand(folder, text.to_owned());
                    return Ok(false);
                }
                self.submit(false)?;
            }
        }
        Ok(false)
    }
    fn sessionCommand(&mut self, args: &[&str]) -> Result<Handled> {
        match args {
            ["list"] => {
                self.dialog = Dialog::Sessions;
                self.spawn(Request::Sessions, Command::Session(SessionCommand::List));
            }
            ["context"] => {
                self.selectedSession()?;
                self.dialogScroll = 0;
                self.dialog = Dialog::Context;
            }
            ["select", reference] => {
                let reference = reference.to_string();
                if reference == "." {
                    self.chooseSession(self.dotSession()?);
                } else {
                    self.chooseSession(reference);
                }
            }
            ["create", recipe, workspace, "--worktree", name @ ..] if name.len() <= 1 => {
                self.spawn(
                    Request::Create,
                    Command::Session(SessionCommand::Create(SessionCreate {
                        recipe: armillaryProtocol::RecipeSelection {
                            id: (*recipe).into(),
                            revision: None,
                        },
                        workspaceId: (*workspace).into(),
                        model: None,
                        controls: None,
                        approvalMode: crate::approvalMode::forNew(),
                        anonymous: crate::approvalMode::anonymous(),
                        worktree: Some(armillaryProtocol::SessionWorktreeRequest {
                            name: name.first().map(|name| (*name).into()),
                        }),
                    })),
                );
            }
            ["create", recipe, workspace] | ["create", recipe, workspace, _] => {
                let revision = args
                    .get(3)
                    .map(|number| number.parse::<u64>())
                    .transpose()
                    .map_err(|_| Failure::new("terminal.command", "Invalid revision"))?;
                self.spawn(
                    Request::Create,
                    Command::Session(SessionCommand::Create(SessionCreate {
                        recipe: armillaryProtocol::RecipeSelection {
                            id: (*recipe).into(),
                            revision,
                        },
                        workspaceId: (*workspace).into(),
                        model: None,
                        controls: None,
                        approvalMode: crate::approvalMode::forNew(),
                        anonymous: crate::approvalMode::anonymous(),
                        worktree: None,
                    })),
                );
            }
            [action @ ("pause" | "resume")] => {
                let session = self
                    .session
                    .clone()
                    .ok_or_else(|| Failure::new("argument.session", "Select a session"))?;
                self.spawn(
                    Request::Operation,
                    Command::Session(SessionCommand::Lifecycle {
                        session,
                        action: (*action).into(),
                    }),
                );
            }
            ["close"] => {
                if self.session.is_none() {
                    return Err(Failure::new("argument.session", "Select a session"));
                }
                self.dialog = Dialog::Close;
            }
            _ => return Err(Failure::new("terminal.command", "Invalid terminal command")),
        }
        Ok(Handled::Clear)
    }
    fn runCommand(&mut self, args: &[&str]) -> Result<Handled> {
        match args {
            ["cancel"] => {
                self.cancel();
                Ok(Handled::Clear)
            }
            ["retry"] => {
                self.submit(true)?;
                Ok(Handled::Keep)
            }
            _ => Err(Failure::new("terminal.command", "Invalid run command")),
        }
    }
    fn openCapabilities(&mut self) -> Result<()> {
        let session = self.selectedSession()?;
        self.dialog = Dialog::Capabilities;
        self.dialogScroll = 0;
        self.capabilities = None;
        self.spawn(
            Request::Capabilities(session.clone()),
            Command::Session(SessionCommand::Capabilities(session)),
        );
        Ok(())
    }
    /// Changes the name, the tags or the worktree of the Session shown.
    fn relabel<F, Fut>(&mut self, change: F) -> Result<()>
    where
        F: FnOnce(ClientPort, String) -> Fut,
        Fut: Future<Output = Result<Value>> + Send + 'static,
    {
        let changed = change(self.client.clone(), self.selectedSession()?);
        self.jobs.spawn(async move {
            Reply {
                request: Request::Labelled,
                result: changed.await,
            }
        });
        Ok(())
    }
    fn worktreeCommand(&mut self, args: &[&str]) -> Result<Handled> {
        match args {
            ["list", workspace @ ..] if workspace.len() <= 1 => {
                let workspace = match workspace.first() {
                    Some(workspace) => (*workspace).to_owned(),
                    None => match self.snapshot() {
                        Some(snapshot) => {
                            crate::wire::text(&snapshot["session"], "workspaceId")?.to_owned()
                        }
                        None => {
                            return Err(Failure::new(
                                "argument.workspace",
                                "Name a workspace or select a session",
                            ));
                        }
                    },
                };
                self.worktreeWorkspace = Some(workspace);
                self.selected = 0;
                self.dialog = Dialog::Worktrees;
                self.listWorktrees();
            }
            ["use", name] => {
                let name = Some((*name).to_owned());
                self.relabel(move |client, session| async move {
                    crate::sessionLabels::relocate(&client, session, name).await
                })?;
            }
            ["leave"] => self.relabel(move |client, session| async move {
                crate::sessionLabels::relocate(&client, session, None).await
            })?,
            ["remove", id] => self.removeWorktree((*id).into(), false),
            ["remove", id, "--discard"] => self.removeWorktree((*id).into(), true),
            _ => return Err(Failure::new("terminal.command", "Invalid terminal command")),
        }
        Ok(Handled::Clear)
    }
    pub(super) fn listWorktrees(&mut self) {
        if let Some(workspace) = self.worktreeWorkspace.clone() {
            self.spawn(
                Request::Worktrees,
                Command::ClientApi(Box::new(ClientApiCommand::Worktrees { workspace })),
            );
        }
    }
    fn removeWorktree(&mut self, worktree: String, discard: bool) {
        self.spawn(
            Request::WorktreeRemoved,
            Command::ClientApi(Box::new(ClientApiCommand::RemoveWorktree {
                worktree,
                request: armillaryProtocol::WorktreeRemoveRequest {
                    discardChanges: Some(discard),
                },
            })),
        );
    }
    fn jobCommand(&mut self, args: &[&str]) -> Result<Handled> {
        match args {
            ["list"] => self.openTasks(),
            ["get", id] => self.openJob((*id).into()),
            ["notice", id] => {
                let session = self.selectedSession()?;
                let id = (*id).to_owned();
                self.spawn(
                    Request::Input(InputRequest::JobNotice(session.clone(), id.clone())),
                    Command::Job(crate::ports::JobCommand::Notice { session, id }),
                );
            }
            ["terminal", id] => self.openTerminal((*id).into())?,
            ["cancel", id] => self.cancelJob((*id).into()),
            ["reconcile", id, path] => {
                let session = self.selectedSession()?;
                self.reconcileJob(session, (*id).into(), (*path).into());
            }
            _ => return Err(Failure::new("terminal.command", "Invalid terminal command")),
        }
        Ok(Handled::Clear)
    }
    fn workflowCommand(&mut self, args: &[&str]) -> Result<Handled> {
        match args {
            ["activity", id, path] => self.openActivity((*id).into(), (*path).into())?,
            ["resume", id] => self.resumeWorkflow((*id).into()),
            ["signal", id, path] => {
                let session = self.selectedSession()?;
                self.signalWorkflow(session, (*id).into(), (*path).into());
            }
            ["reconcile", id, sequence, path] => {
                let session = self.selectedSession()?;
                let sequence = sequence
                    .parse::<u64>()
                    .map_err(|_| Failure::new("argument.sequence", "Invalid activity sequence"))?;
                self.reconcileWorkflow(session, (*id).into(), sequence, (*path).into());
            }
            _ => return Err(Failure::new("terminal.command", "Invalid terminal command")),
        }
        Ok(Handled::Clear)
    }
    fn cronTextCommand(&mut self, text: &str, args: &[&str]) -> Result<Handled> {
        match args {
            ["list"] => {
                self.cronHistory = false;
                self.openCrons();
            }
            ["create", ..] if args.len() > 1 => {
                self.createCron(Some(crate::crons::request(
                    remainder(text, &["/cron", "create"]).as_bytes(),
                )?))?;
                return Ok(Handled::Keep);
            }
            ["retry"] => {
                self.createCron(None)?;
                return Ok(Handled::Keep);
            }
            ["get", id] => self.cronCommand("get", id, None)?,
            ["delete", id] => self.cronCommand("delete", id, None)?,
            ["decide", id, action] if matches!(*action, "run" | "skip") => {
                self.cronCommand("decide", id, Some(action))?
            }
            ["fires", id] => self.cronCommand("fires", id, None)?,
            ["fires", id, before] => self.cronCommand("fires", id, Some(before))?,
            _ => return Err(Failure::new("terminal.command", "Invalid terminal command")),
        }
        Ok(Handled::Clear)
    }
    fn inputTextCommand(&mut self, text: &str, args: &[&str]) -> Result<Handled> {
        match args {
            ["list"] => self.openInputs(),
            ["send", timing, ..] if args.len() > 2 => {
                let input = remainder(text, &["/input", "send", *timing]).to_owned();
                self.queueInput(crate::inputs::priority(timing)?, Some(input))?;
                return Ok(Handled::Keep);
            }
            ["retry"] => {
                self.queueInput(armillaryProtocol::InputPriority::Next, None)?;
                return Ok(Handled::Keep);
            }
            ["withdraw", id] => self.withdrawInput((*id).into())?,
            _ => return Err(Failure::new("terminal.command", "Invalid terminal command")),
        }
        Ok(Handled::Clear)
    }
    pub(super) fn selectedSession(&self) -> Result<String> {
        self.session
            .clone()
            .ok_or_else(|| Failure::new("argument.session", "Select a Session"))
    }
    fn signalWorkflow(&mut self, session: String, id: String, path: String) {
        let client = self.client.clone();
        self.jobs.spawn(async move {
            let result = async {
                let bytes = tokio::fs::read(path)
                    .await
                    .map_err(|error| Failure::new("argument.file", error.to_string()))?;
                let request = crate::waits::request(&bytes)?;
                let result = client
                    .request(Command::Job(JobCommand::SignalWorkflow {
                        session: session.clone(),
                        id: id.clone(),
                        request: Box::new(request.clone()),
                    }))
                    .await?;
                crate::waits::validateResponse(&result, &request)?;
                client
                    .request(Command::Job(JobCommand::Get {
                        session: session.clone(),
                        id: id.clone(),
                    }))
                    .await
            }
            .await;
            Reply {
                request: Request::JobChanged(session, id),
                result,
            }
        });
    }
    fn reconcileWorkflow(&mut self, session: String, id: String, sequence: u64, path: String) {
        let client = self.client.clone();
        self.jobs.spawn(async move {
            let result = async {
                let bytes = tokio::fs::read(path)
                    .await
                    .map_err(|error| Failure::new("argument.file", error.to_string()))?;
                if bytes.len() > 131072 {
                    return Err(Failure::new("argument.file", "Request exceeds 128 KiB"));
                }
                let request: Value = serde_json::from_slice(&bytes)
                    .map_err(|error| Failure::new("argument.json", error.to_string()))?;
                validate("WorkflowReconcileRequest", &request)
                    .map_err(|error| Failure::new("argument.json", error))?;
                let activity = client
                    .request(Command::Job(JobCommand::ReconcileWorkflowActivity {
                        session: session.clone(),
                        id: id.clone(),
                        sequence,
                        request: Box::new(
                            serde_json::from_value(request).expect("Validated request"),
                        ),
                    }))
                    .await?;
                validate("WorkflowActivity", &activity)
                    .map_err(|error| Failure::new("protocol.invalid", error))?;
                client
                    .request(Command::Job(JobCommand::Get {
                        session: session.clone(),
                        id: id.clone(),
                    }))
                    .await
            }
            .await;
            Reply {
                request: Request::JobChanged(session, id),
                result,
            }
        });
    }
    fn reconcileJob(&mut self, session: String, id: String, path: String) {
        let client = self.client.clone();
        self.jobs.spawn(async move {
            let result = async {
                let bytes = tokio::fs::read(path)
                    .await
                    .map_err(|error| Failure::new("argument.file", error.to_string()))?;
                if bytes.len() as u64 > armillaryProtocol::LIMIT_REQUEST_BYTES {
                    return Err(Failure::new("argument.file", "Request exceeds 1 MiB"));
                }
                let request = serde_json::from_slice(&bytes)
                    .map_err(|error| Failure::new("argument.json", error.to_string()))?;
                client
                    .request(Command::Job(JobCommand::Reconcile {
                        session: session.clone(),
                        id: id.clone(),
                        request,
                    }))
                    .await
            }
            .await;
            Reply {
                request: Request::JobChanged(session, id),
                result,
            }
        });
    }
    fn cancel(&mut self) {
        if let Some(id) = self
            .activeRun()
            .and_then(|run| run["id"].as_str())
            .map(String::from)
        {
            self.spawn(
                Request::Operation,
                Command::Session(SessionCommand::Cancel(id)),
            );
        } else {
            self.notice = self.locale.t(M::TuiNoRun);
        }
    }
    fn history(&mut self, previous: bool) {
        if self.draft.history.is_empty() {
            return;
        }
        let index = if previous {
            match self.historyIndex {
                Some(current) => current.saturating_sub(1),
                None => {
                    self.historySaved = self.editor.buffer.text.clone();
                    self.draft.history.len() - 1
                }
            }
        } else {
            self.historyIndex
                .map_or(self.draft.history.len(), |current| current + 1)
        };
        if index >= self.draft.history.len() {
            self.historyIndex = None;
            self.editor.replace(self.historySaved.clone());
        } else {
            self.historyIndex = Some(index);
            self.editor.replace(self.draft.history[index].clone());
        }
    }
    pub(super) fn key(&mut self, mut key: KeyEvent) -> Result<bool> {
        if key.kind != KeyEventKind::Press {
            return Ok(false);
        }
        if key.code == KeyCode::Char('h') && key.modifiers == KeyModifiers::CONTROL {
            key = KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE);
        }
        if self.keys.action(key) == Some(Action::Quit) {
            return Ok(self.actionKey(Action::Quit)? == Some(true));
        }
        if matches!(self.dialog, Dialog::Terminal) {
            return self.terminalKey(key);
        }
        if matches!(self.dialog, Dialog::GatewaySecret) {
            return self.secretKey(key);
        }
        if self.prefix {
            self.prefix = false;
            if !(key.modifiers - KeyModifiers::SHIFT).is_empty() {
                return Ok(false);
            }
            if key.code != KeyCode::Esc && !self.workbenchKey(key)? {
                self.notice = self.locale.t(M::WorkbenchKeys);
            } else if self.notice == self.locale.t(M::WorkbenchPrefix) {
                self.notice.clear();
            }
            return Ok(false);
        }
        if matches!(self.dialog, Dialog::None) {
            if self.keys.action(key) == Some(Action::Workbench) {
                self.prefix = true;
                self.notice = self.locale.t(M::WorkbenchPrefix);
                return Ok(false);
            }
            if self.sidebar.is_some() {
                if key.modifiers.is_empty() {
                    self.sidebarKey(key.code)?;
                }
                return Ok(false);
            }
        }
        if self.suggesting()
            && key.modifiers.is_empty()
            && self.pasteUntil.is_none_or(|until| Instant::now() >= until)
            && self.choiceKey(key.code)?
        {
            return Ok(false);
        }
        if matches!(self.dialog, Dialog::None)
            && (key.modifiers - KeyModifiers::SHIFT).is_empty()
            && let Some(vim) = &mut self.vim
            && vim.key(&mut self.editor, key, self.inputWidth)
        {
            self.hideSuggestions = true;
            self.menuSelection = None;
            self.persist()?;
            return Ok(false);
        }
        if key.code == KeyCode::Esc && key.modifiers.is_empty() {
            self.hideSuggestions = true;
            self.menuSelection = None;
            self.dialogScroll = 0;
            self.dialog = match self.dialog {
                Dialog::Menu => self
                    .menuParent
                    .take()
                    .map_or(Dialog::None, |parent| *parent),
                Dialog::CancelJob(_) => Dialog::Job,
                Dialog::DraftObjects => {
                    self.selected = self
                        .draftKind
                        .take()
                        .ok_or_else(|| Failure::new("terminal.state", "Missing draft kind"))?;
                    Dialog::DraftKinds
                }
                Dialog::ModelEditor if self.draftKind.is_some() => Dialog::DraftObjects,
                Dialog::DraftKinds => {
                    self.draftKind = None;
                    Dialog::None
                }
                Dialog::Job => Dialog::Tasks,
                Dialog::NewWorkspace(ref r) => {
                    self.selected = self
                        .creationRecipes
                        .iter()
                        .position(|entry| entry == r)
                        .ok_or_else(|| Failure::new("terminal.state", "Missing selected recipe"))?;
                    Dialog::NewRecipe
                }
                Dialog::NewRecipe => Dialog::Sessions,
                Dialog::WorktreeRemove(_) => Dialog::Worktrees,
                _ => Dialog::None,
            };
            return Ok(false);
        }
        if !matches!(self.dialog, Dialog::None) {
            if self.keys.action(key) == Some(Action::Menu)
                && !matches!(
                    self.dialog,
                    Dialog::Approval(_)
                        | Dialog::Dialogue(_)
                        | Dialog::Resolution
                        | Dialog::Close
                        | Dialog::WorktreeRemove(_)
                        | Dialog::CancelJob(_)
                )
            {
                self.openMenu();
                return Ok(false);
            }
            if matches!(self.dialog, Dialog::Menu) {
                self.menuKey(key)?;
            } else if key.modifiers.is_empty()
                || (key.modifiers == KeyModifiers::SHIFT
                    && matches!(self.dialog, Dialog::Dialogue(_)))
            {
                self.dialogKey(key.code)?;
            }
            return Ok(false);
        }
        if key.code == KeyCode::BackTab {
            self.cycleApprovalMode();
            return Ok(false);
        }
        if key.modifiers.is_empty() && self.shortcutKey(key.code) {
            return Ok(false);
        }
        if let Some(action) = self.keys.action(key) {
            if let Some(quit) = self.actionKey(action)? {
                return Ok(quit);
            }
        } else {
            self.editKey(key)?;
        }
        self.persist()?;
        Ok(false)
    }
    fn dialogKey(&mut self, code: KeyCode) -> Result<()> {
        if code == KeyCode::PageUp {
            self.dialogScroll = self.dialogScroll.saturating_sub(10);
            return Ok(());
        }
        if code == KeyCode::PageDown {
            self.dialogScroll = self.dialogScroll.saturating_add(10);
            return Ok(());
        }
        if matches!(self.dialog, Dialog::Tasks | Dialog::Job | Dialog::Activity) {
            self.taskKey(code);
            return Ok(());
        }
        if matches!(self.dialog, Dialog::Inputs) {
            let ids = self.inputIds();
            match code {
                KeyCode::Up => self.inputSelected = self.inputSelected.saturating_sub(1),
                KeyCode::Down => {
                    self.inputSelected = (self.inputSelected + 1).min(ids.len().saturating_sub(1))
                }
                KeyCode::Char('w') if self.jobs.is_empty() => {
                    if let Some(id) = ids.get(self.inputSelected) {
                        self.withdrawInput(id.clone())?;
                    }
                }
                _ => (),
            }
            return Ok(());
        }
        match &self.dialog {
            Dialog::Settings => self.settingsKey(code)?,
            Dialog::Theme(index) => match code {
                KeyCode::Up => self.dialog = Dialog::Theme(index.saturating_sub(1)),
                KeyCode::Down => self.dialog = Dialog::Theme((index + 1).min(Theme::ALL.len() - 1)),
                KeyCode::Enter => {
                    let chosen = Theme::ALL[*index];
                    chosen.save(&self.directory)?;
                    self.theme = chosen;
                    self.dialog = Dialog::None;
                }
                _ => {}
            },
            Dialog::Language(index) => {
                let index = *index;
                match code {
                    KeyCode::Up => self.dialog = Dialog::Language(index.saturating_sub(1)),
                    KeyCode::Down => {
                        let last = crate::registry::LANGUAGES.len() - 1;
                        self.dialog = Dialog::Language((index + 1).min(last));
                    }
                    KeyCode::Enter => {
                        self.chooseLanguage(index);
                        self.dialog = Dialog::None;
                    }
                    _ => {}
                }
            }
            Dialog::ColorMode(index) => {
                let index = *index;
                match code {
                    KeyCode::Up => self.dialog = Dialog::ColorMode(index.saturating_sub(1)),
                    KeyCode::Down => {
                        let last = crate::terminal::preferences::COLOR_MODES.len() - 1;
                        self.dialog = Dialog::ColorMode((index + 1).min(last));
                    }
                    KeyCode::Enter => {
                        self.chooseColorMode(index)?;
                        self.dialog = Dialog::None;
                    }
                    _ => {}
                }
            }
            Dialog::NewRecipe | Dialog::NewWorkspace(_) => self.creationKey(code)?,
            Dialog::DraftKinds | Dialog::DraftObjects => self.draftChoiceKey(code)?,
            Dialog::ModelEditor if code == KeyCode::Char('v') => {
                self.modelEditorCommand("/draft validate")?;
            }
            Dialog::ModelEditor if code == KeyCode::Char('g') => {
                self.modelEditorCommand("/draft get")?;
            }
            Dialog::CancelJob(id) if code == KeyCode::Char('y') => {
                let id = id.clone();
                self.dialog = Dialog::Job;
                self.cancelJob(id);
            }
            Dialog::Worktrees => match code {
                KeyCode::Up => self.selected = self.selected.saturating_sub(1),
                KeyCode::Down => {
                    self.selected = (self.selected + 1).min(self.worktrees.len().saturating_sub(1))
                }
                // Only a ready worktree that no open Session holds can be removed.
                KeyCode::Char('r' | 'R') => {
                    if let Some(view) = self.worktrees.get(self.selected).filter(|view| {
                        view.state == armillaryProtocol::WorktreeState::Ready
                            && view.sessionId.is_none()
                    }) {
                        let clean = view
                            .changes
                            .as_ref()
                            .is_some_and(|changes| changes.files == 0 && changes.commits == 0);
                        if clean {
                            let id = view.id.clone();
                            self.removeWorktree(id, false);
                        } else {
                            self.dialog = Dialog::WorktreeRemove(Box::new(view.clone()));
                        }
                    }
                }
                _ => {}
            },
            Dialog::WorktreeRemove(view) => {
                if let KeyCode::Char('y' | 'Y') = code {
                    let id = view.id.clone();
                    self.removeWorktree(id, true);
                    self.dialog = Dialog::Worktrees;
                }
            }
            Dialog::Sessions => match code {
                KeyCode::Char('n') => self.openCreation(),
                KeyCode::Up => self.selected = self.selected.saturating_sub(1),
                KeyCode::Down => {
                    self.selected = (self.selected + 1).min(self.sessions.len().saturating_sub(1))
                }
                // Opening a Session acts on the list as shown, whatever else is in flight.
                KeyCode::Enter => {
                    if let Some(id) = self
                        .sessions
                        .get(self.selected)
                        .map(|session| session.id.clone())
                    {
                        self.chooseSession(id);
                        self.dialog = Dialog::None;
                    }
                }
                _ => {}
            },
            Dialog::Resolution => match code {
                KeyCode::Char('u') => self.resolve("unknown", None),
                KeyCode::Char('a') => self.resolve("applied", None),
                KeyCode::Char('n') => self.resolve("notApplied", None),
                _ => {}
            },
            Dialog::Dialogue(_) => self.dialogueKey(code)?,
            Dialog::Approval(approval) => {
                let remember = match code {
                    KeyCode::Char('s') => Some("session"),
                    KeyCode::Char('w') => Some("workspace"),
                    _ => None,
                }
                .filter(|_| approval.get("suggestedRules").is_some());
                if remember.is_some() || matches!(code, KeyCode::Char('a' | 'd')) {
                    let id = crate::wire::text(approval, "id")?.to_string();
                    self.spawn(
                        Request::Operation,
                        Command::Session(SessionCommand::Approve {
                            approval: id,
                            previewDigest: approval["preview"]["digest"]
                                .as_str()
                                .map(str::to_owned),
                            decision: if code == KeyCode::Char('d') {
                                "deny"
                            } else {
                                "approve"
                            }
                            .into(),
                            remember: remember.map(str::to_owned),
                            answers: None,
                        }),
                    );
                    self.dialog = Dialog::None;
                }
            }
            Dialog::Close if self.jobs.is_empty() && code == KeyCode::Char('y') => {
                if let Some(session) = &self.session {
                    self.spawn(
                        Request::Operation,
                        Command::Session(SessionCommand::Lifecycle {
                            session: session.clone(),
                            action: "close".into(),
                        }),
                    );
                    self.dialog = Dialog::None;
                }
            }
            _ => {}
        }
        Ok(())
    }
    // Returns whether the key was a fixed shortcut that opens a dialog or scrolls the transcript.
    fn shortcutKey(&mut self, code: KeyCode) -> bool {
        match code {
            KeyCode::F(1) => {
                self.dialog = Dialog::Help;
                self.dialogScroll = 0;
            }
            KeyCode::F(2) => {
                self.openSessions();
            }

            KeyCode::F(7) if self.session.is_none() => self.openSessions(),
            KeyCode::F(7) => self.openTasks(),
            KeyCode::F(6) => {
                if let Some(approval) = self.pendingApproval() {
                    self.openApproval(approval);
                } else if !self.openResolution() {
                    self.notice = self.locale.t(M::TuiNoApproval);
                }
            }
            KeyCode::PageUp => {
                self.scroll = self
                    .scroll
                    .saturating_add(10)
                    .min(self.transcriptLength().saturating_sub(1));
            }
            KeyCode::PageDown => self.scroll = self.scroll.saturating_sub(10),
            _ => return false,
        }
        true
    }
    // Returns the quit decision when the action itself settled the draft; otherwise the caller persists.
    fn actionKey(&mut self, action: Action) -> Result<Option<bool>> {
        match action {
            Action::Retry if !self.jobs.is_empty() => self.notice = self.locale.t(M::TuiBusy),
            Action::Send if self.pasteUntil.is_some_and(|until| Instant::now() < until) => {
                // Where a paste comes key by key, the end of a line in it is this key.
                if cfg!(windows) {
                    self.pasteUntil = Some(Instant::now() + Duration::from_millis(200));
                    if !self.editor.insert("\n") {
                        return Err(Failure::new("terminal.limit", "Paste too large"));
                    }
                }
                self.notice = self.locale.t(M::TuiPaste);
            }
            Action::Menu => self.openMenu(),
            Action::Inputs if self.session.is_some() => self.openInputs(),
            Action::Inputs => self.openSessions(),
            Action::Newline => {
                if !self.editor.insert("\n") {
                    return Err(Failure::new("terminal.limit", "Input too large"));
                }
            }
            Action::Send => {
                if self.editor.buffer.text.starts_with('/')
                    && !self.editor.buffer.text.starts_with("//")
                {
                    // Session navigation can supersede an earlier read. Other commands
                    // retain their existing protection against repeated mutations.
                    let text = self.editor.buffer.text.trim();
                    if !self.jobs.is_empty()
                        && !matches!(
                            text,
                            "/session list" | "/session create" | "/session context"
                        )
                        && !text.starts_with("/session select ")
                    {
                        self.notice = self.locale.t(M::TuiBusy);
                        return Ok(None);
                    }
                    return self.command().map(Some);
                }
                if self.selecting || self.creating {
                    self.notice = self.locale.t(M::TuiBusy);
                } else if self.session.is_none() || self.viewing() != self.session.as_deref() {
                    self.openSessions();
                } else if self.pending && !self.jobs.is_empty() {
                    self.notice = self.locale.t(M::TuiBusy);
                } else {
                    self.submit(false)?;
                }
            }
            Action::Retry => self.submit(true)?,
            Action::Cancel => self.cancel(),
            Action::Clear => self.editor.replace(String::new()),
            Action::Previous => self.history(true),
            Action::Next => self.history(false),
            Action::Undo => self.editor.undo(),
            Action::Redo => self.editor.redo(),
            Action::Reasoning => {
                self.details = !self.details;
                self.invalidate();
            }
            Action::Follow => self.scroll = 0,
            // The prefix is taken before actions.
            Action::Workbench => self.prefix = true,
            Action::Quit => {
                self.persist()?;
                return Ok(Some(true));
            }
        }
        Ok(None)
    }
    fn editKey(&mut self, key: KeyEvent) -> Result<()> {
        self.hideSuggestions = false;
        self.menuSelection = None;
        match key.code {
            KeyCode::Char(character)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                if !self.editor.insert(&character.to_string()) {
                    return Err(Failure::new("terminal.limit", "Input too large"));
                }
                self.historyIndex = None;
            }

            KeyCode::Left => self.editor.left(),
            KeyCode::Right => self.editor.right(),
            KeyCode::Up => self.editor.vertical(false, self.inputWidth),
            KeyCode::Down => self.editor.vertical(true, self.inputWidth),
            KeyCode::Home => self.editor.home(),
            KeyCode::End => self.editor.end(),
            KeyCode::Backspace => self.editor.backspace(),
            KeyCode::Delete => self.editor.delete(),
            _ => {}
        }
        Ok(())
    }
}
