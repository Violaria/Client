use super::*;
use crate::Terminal::Theme::Theme;
use ArmillaryClientOrchestration::Slash::SessionAction;

// Result of matching editor text against the terminal command grammar.
pub(super) enum Handled {
    Clear,
    Keep,
    Unmatched,
}
impl App {
    pub(super) fn Submit(&mut self, Retry: bool) -> Result<()> {
        if Retry
            && let Some(Session) = &self.Session
            && self.CandidatePending(Session)?
        {
            return self.MutateCandidate(None);
        }
        if Retry
            && let Some(Session) = &self.Session
            && self.AgentPending(Session)?
        {
            return self.MutateAgent(None);
        }
        if Retry
            && let Some(Session) = &self.Session
            && self.CronPending(Session)?
        {
            return self.CreateCron(None);
        }
        if Retry
            && let Some(Session) = &self.Session
            && self.InputPending(Session)?
        {
            return self.QueueInput(ArmillaryProtocol::InputPriority::Next, None);
        }
        if !Retry && self.ActiveRun().is_some() {
            let Input = self.Editor.Buffer.Text.clone();
            if Input.trim().is_empty() {
                return Ok(());
            }
            return self.QueueInput(ArmillaryProtocol::InputPriority::Next, Some(Input));
        }
        if self.Session.is_none() && self.Folder.is_some() {
            let Message = self.Editor.Buffer.Text.clone();
            self.OpenCreation();
            self.FirstMessage = Some(Message).filter(|Text| !Text.trim().is_empty());
            return Ok(());
        }
        let Session = self
            .Session
            .clone()
            .ok_or_else(|| Failure::New("Argument.Session", "Select a session"))?;
        self.Persist()?;
        let Submission = Submission::Open(&StateDirectory()?, &self.Scope, &Session)?;
        let Request = if Retry {
            None
        } else {
            let Input = self.Editor.Buffer.Text.clone();
            if Input.trim().is_empty() {
                return Ok(());
            }
            let mut Request = self.Conversation()?.Message(Input)?;
            Request.Attachments = self.TakeAttachments(&Session);
            Some(Request)
        };
        let Prepared =
            ArmillaryClientOrchestration::Outbox::Prepared::New(Submission, Request, None)?;
        let Original = self.Editor.Buffer.Text.clone();
        let mut Next = self.Draft.clone();
        let History = crate::Context::Draft(Prepared.Request());
        if Next.History.last() != Some(&History) {
            Next.History.push(History);
            if Next.History.len() > 100 {
                Next.History.remove(0);
            }
        }
        self.Store.Save(&Next)?;
        self.Draft = Next;
        self.HistoryIndex = None;
        self.Pending = true;
        self.Submitting = true;
        let Client = self.Client.clone();
        let ClearIf = if Retry {
            crate::Context::Draft(Prepared.Request())
        } else {
            Original
        };
        self.Jobs.spawn(async move {
            Reply {
                Request: Request::Submit(Session, ClearIf),
                Result: Prepared.Send(&Client).await,
            }
        });
        Ok(())
    }
    /// Imports a file into the selected Session for its next message.
    /// The window in force for the selected Session, from its latest reading.
    fn CompactionWindowNotice(&self) -> String {
        use crate::CompactionWindow::Label;
        let Reading = self
            .Snapshot()
            .and_then(|Snapshot| Snapshot["ContextMeasurement"].get("Compaction"))
            .and_then(|Value| {
                serde_json::from_value::<ArmillaryProtocol::ContextCompactionReading>(Value.clone())
                    .ok()
            });
        if let Some(Reading) = Reading {
            return self.Locale.T(M::AutocompactShow {
                Window: &Label(Reading.WindowTokens),
                Source: &self
                    .Locale
                    .T(crate::CompactionWindow::SourceMessage(&Reading.Source)),
                Trigger: &Label(Reading.TriggerTokens),
            });
        }
        match crate::CompactionWindow::Pin() {
            Some(Pin) => self.Locale.T(M::AutocompactPinned {
                Window: &Label(Pin.Tokens),
                Source: &self
                    .Locale
                    .T(crate::CompactionWindow::PinMessage(&Pin.Source)),
            }),
            None => self.Locale.T(M::AutocompactUnknown),
        }
    }
    /// Saves `value` (or `auto`) as the user's window for the model of the latest reading.
    fn SaveCompactionWindow(&mut self, Value: &str) -> Result<()> {
        let Binding = self
            .Snapshot()
            .and_then(|Snapshot| Snapshot["ContextMeasurement"]["Binding"]["Id"].as_str())
            .map(str::to_owned)
            .ok_or_else(|| {
                Failure::New("Autocompact.Model", self.Locale.T(M::AutocompactNoModel))
            })?;
        let Tokens = if Value.eq_ignore_ascii_case("Auto") {
            None
        } else {
            Some(crate::CompactionWindow::FromCommand(Value).ok_or_else(|| {
                Failure::New(
                    "Argument.CompactionWindow",
                    self.Locale.T(M::AutocompactInvalid { Value }),
                )
            })?)
        };
        let Client = self.Client.clone();
        let Model = Binding.clone();
        self.Jobs.spawn(async move {
            let Result = async {
                let Current: ArmillaryProtocol::CompactionSettings = crate::Wire::Decode(
                    &Client
                        .Request(Command::Host(HostCommand::CompactionSettings))
                        .await?,
                )?;
                let mut Models = Current.Models.clone();
                match Tokens {
                    Some(Tokens) => {
                        Models.insert(Model.clone(), Tokens);
                    }
                    None => {
                        Models.remove(&Model);
                    }
                }
                Client
                    .Request(Command::Host(HostCommand::PublishCompactionSettings(
                        ArmillaryProtocol::CompactionSettingsUpdate {
                            ExpectedVersion: Current.Version,
                            AutoCompactWindow: Current.AutoCompactWindow,
                            Models,
                            IdleCompaction: Current.IdleCompaction,
                        },
                    )))
                    .await
            }
            .await;
            Reply {
                Result,
                Request: Request::CompactionWindow(Binding, Tokens),
            }
        });
        Ok(())
    }
    fn Attach(&mut self, Path: &str) -> Result<()> {
        let Session = self
            .Session
            .clone()
            .ok_or_else(|| Failure::New("Argument.Session", "Select a session"))?;
        let Path = std::path::Path::new(Path.trim().trim_matches('"'));
        let Bytes = std::fs::read(Path)
            .map_err(|Error| Failure::New("Argument.File", Error.to_string()))?;
        if Bytes.len() as u64 > ArmillaryProtocol::LimitMediaAttachmentBytes {
            return Err(Failure::New(
                "Attachment.Limit",
                "Media attachment exceeds its byte limit",
            ));
        }
        let Name = Path.file_name().map_or_else(
            || Path.display().to_string(),
            |Name| Name.to_string_lossy().into_owned(),
        );
        self.Notice = self.Locale.T(M::AttachUploading { Name: &Name });
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            Reply {
                Result: Client
                    .ImportSessionAttachment(&Session, Bytes)
                    .await
                    .map(|Reference| serde_json::json!(Reference)),
                Request: Request::Attached(Session, Name),
            }
        });
        Ok(())
    }
    /// The file names staged for the selected Session's next message.
    fn StagedNames(&self) -> String {
        self.Attachments
            .iter()
            .filter(|(Owner, _, _)| Some(Owner) == self.Session.as_ref())
            .map(|(_, Name, _)| Name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }
    /// Takes the attachments staged for `session`, for the message being sent.
    pub(super) fn TakeAttachments(&mut self, Session: &str) -> Option<Vec<String>> {
        let mut Taken = Vec::new();
        self.Attachments.retain(|(Owner, _, Reference)| {
            if Owner == Session {
                Taken.push(Reference.Id.clone());
                false
            } else {
                true
            }
        });
        (!Taken.is_empty()).then_some(Taken)
    }
    pub(super) fn Command(&mut self) -> Result<bool> {
        let Text = self.Editor.Buffer.Text.trim().to_string();
        self.CommandText(&Text)
    }
    pub(super) fn CommandText(&mut self, Text: &str) -> Result<bool> {
        if Text.trim().eq_ignore_ascii_case("/phones") {
            self.OpenPhones();
            self.ConsumeCommand(Text)?;
            return Ok(false);
        }
        let Text = &crate::App::Spelling::Slash(Text);
        if self.SessionTextCommand(Text)?
            || self.ProcessTextCommand(Text)?
            || self.CandidateTextCommand(Text)?
            || self.ResearchTextCommand(Text)?
            || self.McpTextCommand(Text)?
            || self.ModelEditorCommand(Text)?
            || self.GatewayTextCommand(Text)?
            || self.AgentTextCommand(Text)?
        {
            return Ok(false);
        }
        let Args: Vec<_> = Text.split_whitespace().collect();
        use ArmillaryClientOrchestration::Slash::{Op, Parse};
        let Handled = match Parse(
            Text,
            &Args,
            crate::ApprovalMode::ForNew(),
            crate::ApprovalMode::Anonymous(),
        )? {
            Op::Help => {
                self.Dialog = Dialog::Help;
                self.DialogScroll = 0;
                Handled::Clear
            }
            Op::Hooks => {
                self.Dialog = Dialog::Hooks;
                self.DialogScroll = 0;
                self.HooksView = None;
                self.Notice = self.Locale.T(M::HookPending);
                self.Spawn(Request::Hooks, Command::Host(HostCommand::Hooks));
                Handled::Clear
            }
            Op::CopyArgs(Words) => {
                self.CopyCommand(Words)?;
                Handled::Clear
            }
            Op::Stats => {
                self.RequestStatistics(None)?;
                Handled::Clear
            }
            Op::ReleaseNotes => {
                self.ReleaseNotesCommand();
                Handled::Clear
            }
            Op::Status => {
                self.StatusCommand();
                Handled::Clear
            }
            Op::ThinkBack => {
                self.RequestStatistics(Some(crate::UsageStatistics::ThisYear()))?;
                Handled::Clear
            }
            Op::VimArgs(Words) => {
                self.VimCommand(Words)?;
                Handled::Clear
            }
            Op::ColorArgs(Words) => {
                self.ColorCommand(Words)?;
                Handled::Clear
            }
            Op::Statusline => {
                self.StatusLineCommand(Remainder(Text, &["/statusline"]))?;
                Handled::Clear
            }
            Op::Keybindings => {
                self.KeysCommand()?;
                Handled::Clear
            }
            Op::Export => {
                self.ExportCommand(Remainder(Text, &["/export"]))?;
                Handled::Clear
            }
            Op::Workflows => {
                self.SelectedSession()?;
                self.OpenTasks();
                Handled::Clear
            }
            Op::WorkflowsArgs(Args) => self.WorkflowCommand(Args)?,
            Op::Exit => return Ok(true),
            Op::Settings => {
                self.OpenSettings()?;
                Handled::Clear
            }
            Op::Set(Name, Value) => self.SetCommand(Name, Value)?,
            Op::PermissionsArgs(Words) => self.PermissionsCommand(Words),
            Op::ResolveArgs(Words) => self.ResolveCommand(Text, Words),
            Op::Approve(Mode) => self.ApproveCommand(Mode)?,
            Op::Messages(Mode) => self.MessagesCommand(Mode)?,
            Op::Instructions(Change) => self.InstructionsCommand(Change)?,
            Op::Autocompact => {
                self.Notice = self.CompactionWindowNotice();
                Handled::Clear
            }
            Op::AutocompactValue(Value) => {
                self.SaveCompactionWindow(Value)?;
                Handled::Clear
            }
            Op::Attach => {
                let Names = self.StagedNames();
                self.Notice = if Names.is_empty() {
                    self.Locale.T(M::AttachNone)
                } else {
                    self.Locale.T(M::AttachList { Names: &Names })
                };
                Handled::Clear
            }
            Op::AttachPath(Path) => {
                self.Attach(&Path)?;
                Handled::Clear
            }
            Op::Detach => {
                let Session = self.Session.clone();
                self.Attachments
                    .retain(|(Owner, _, _)| Some(Owner) != Session.as_ref());
                self.Notice = self.Locale.T(M::AttachCleared);
                Handled::Clear
            }
            Op::LanguageArgs(Words) => {
                self.LanguageCommand(Words)?;
                Handled::Clear
            }
            Op::LocationArgs(Words) => {
                self.LocationCommand(Words)?;
                Handled::Clear
            }
            Op::ColorModeArgs(Words) => {
                self.ColorModeCommand(Words)?;
                Handled::Clear
            }
            Op::Skill => {
                self.Dialog = Dialog::Skills;
                self.DialogScroll = 0;
                Handled::Clear
            }
            Op::Capability => {
                self.OpenCapabilities()?;
                Handled::Clear
            }
            Op::Theme => {
                let Index = Theme::All
                    .iter()
                    .position(|Theme| *Theme == self.Theme)
                    .expect("Listed theme");
                self.Dialog = Dialog::Theme(Index);
                self.DialogScroll = 0;
                Handled::Clear
            }
            Op::Menu => {
                self.OpenMenu();
                Handled::Clear
            }
            Op::JobArgs(Rest) => {
                self.SelectedSession()?;
                self.JobCommand(Rest)?
            }
            Op::WorktreeArgs(Rest) => self.WorktreeCommand(Rest)?,
            Op::WorkflowArgs(Rest) => self.WorkflowCommand(Rest)?,
            Op::CronArgs(Rest) => self.CronTextCommand(Text, Rest)?,

            Op::Session(Action) => self.SessionAction(Text, Action)?,
            Op::Unmatched => Handled::Unmatched,
        };
        match Handled {
            Handled::Clear => {
                self.ConsumeCommand(Text)?;
            }
            Handled::Keep => {}
            Handled::Unmatched => {
                if Args.first() != Some(&"/compact")
                    && let Err(Error) = crate::Skills::Input(Text.to_owned(), self.Snapshot())
                {
                    let Some(Folder) = self.WorkingFolder() else {
                        return Err(Error);
                    };
                    if Text.split_whitespace().next() == Some("/rewind")
                        && self.ActiveRun().is_some()
                    {
                        self.Notice = self.Locale.T(M::DeskRunning);
                        return Ok(false);
                    }
                    self.DeskCommand(Folder, Text.to_owned());
                    return Ok(false);
                }
                self.Submit(false)?;
            }
        }
        Ok(false)
    }
    fn SessionAction(&mut self, Text: &str, Action: SessionAction<'_>) -> Result<Handled> {
        Ok(match Action {
            SessionAction::SessionList => {
                self.OpenSessions();
                Handled::Clear
            }
            SessionAction::Context => {
                self.SelectedSession()?;
                self.DialogScroll = 0;
                self.Dialog = Dialog::Context;
                Handled::Clear
            }
            SessionAction::Select(Id) => {
                self.ChooseSession(if Id == "." {
                    self.DotSession()?
                } else {
                    Id.into()
                });
                Handled::Clear
            }
            SessionAction::Create => {
                self.OpenCreation();
                Handled::Clear
            }
            SessionAction::Start(Body) => {
                self.Spawn(
                    Request::Create,
                    ArmillaryClientOrchestration::Sessions::Create(*Body),
                );
                Handled::Clear
            }
            SessionAction::Lifecycle(Action) => {
                self.Spawn(
                    Request::Operation,
                    ArmillaryClientOrchestration::Sessions::Lifecycle(
                        self.SelectedSession()?,
                        Action.into(),
                    ),
                );
                Handled::Clear
            }
            SessionAction::Close => {
                self.SelectedSession()?;
                self.Dialog = Dialog::Close;
                Handled::Clear
            }
            SessionAction::Cancel => {
                self.Cancel();
                Handled::Clear
            }
            SessionAction::Retry => {
                self.Submit(true)?;
                Handled::Keep
            }
            SessionAction::Inputs => {
                self.OpenInputs();
                Handled::Clear
            }
            SessionAction::Queue(Priority, Input) => {
                self.QueueInput(Priority, Input)?;
                Handled::Keep
            }
            SessionAction::Withdraw(Id) => {
                self.WithdrawInput(Id.into())?;
                Handled::Clear
            }
            SessionAction::Split(Direction) => {
                self.Workbench
                    .Split(Direction, crate::Workbench::View::Lobby);
                self.WorkbenchChanged()?;
                Handled::Clear
            }
            SessionAction::Fork(Prompt) => {
                self.ForkSession(Prompt, false)?;
                Handled::Clear
            }
            SessionAction::Rename(Name) => {
                if Name.is_none() {
                    self.Notice = self.Locale.T(M::SessionNaming);
                }
                self.Relabel(move |Client, Session| async move {
                    crate::SessionLabels::Rename(&Client, Session, Name).await
                })?;
                Handled::Clear
            }
            SessionAction::Tag(Tags) => {
                self.Relabel(move |Client, Session| async move {
                    crate::SessionLabels::Tag(&Client, Session, Tags).await
                })?;
                Handled::Clear
            }
            SessionAction::Schedules => self.CronTextCommand(Text, &["List"])?,
            SessionAction::Stop(Id) => self.CronTextCommand(Text, &["Delete", Id])?,
            SessionAction::Proactive(Request) => {
                self.CreateCron(Some(Request))?;
                Handled::Keep
            }
        })
    }
    fn OpenCapabilities(&mut self) -> Result<()> {
        let Session = self.SelectedSession()?;
        self.Dialog = Dialog::Capabilities;
        self.DialogScroll = 0;
        self.Capabilities = None;
        self.Spawn(
            Request::Capabilities(Session.clone()),
            Command::Session(SessionCommand::Capabilities(Session)),
        );
        Ok(())
    }
    /// Changes the name, the tags or the worktree of the Session shown.
    fn Relabel<F, Fut>(&mut self, Change: F) -> Result<()>
    where
        F: FnOnce(ClientPort, String) -> Fut,
        Fut: Future<Output = Result<Value>> + Send + 'static,
    {
        let Changed = Change(self.Client.clone(), self.SelectedSession()?);
        self.Jobs.spawn(async move {
            Reply {
                Request: Request::Labelled,
                Result: Changed.await,
            }
        });
        Ok(())
    }
    fn WorktreeCommand(&mut self, Args: &[&str]) -> Result<Handled> {
        match Args {
            ["List", Workspace @ ..] if Workspace.len() <= 1 => {
                let Workspace = match Workspace.first() {
                    Some(Workspace) => (*Workspace).to_owned(),
                    None => match self.Snapshot() {
                        Some(Snapshot) => {
                            crate::Wire::Text(&Snapshot["Session"], "WorkspaceId")?.to_owned()
                        }
                        None => {
                            return Err(Failure::New(
                                "Argument.Workspace",
                                "Name a workspace or select a session",
                            ));
                        }
                    },
                };
                self.WorktreeWorkspace = Some(Workspace);
                self.Selected = 0;
                self.Dialog = Dialog::Worktrees;
                self.ListWorktrees();
            }
            ["Use", Name] => {
                let Name = Some((*Name).to_owned());
                self.Relabel(move |Client, Session| async move {
                    crate::SessionLabels::Relocate(&Client, Session, Name).await
                })?;
            }
            ["Leave"] => self.Relabel(move |Client, Session| async move {
                crate::SessionLabels::Relocate(&Client, Session, None).await
            })?,
            ["Remove", Id] => self.RemoveWorktree((*Id).into(), false),
            ["Remove", Id, "--Discard"] => self.RemoveWorktree((*Id).into(), true),
            _ => return Err(Failure::New("Terminal.Command", "Invalid terminal command")),
        }
        Ok(Handled::Clear)
    }
    pub(super) fn ListWorktrees(&mut self) {
        if let Some(Workspace) = self.WorktreeWorkspace.clone() {
            self.Spawn(
                Request::Worktrees,
                Command::ClientApi(Box::new(ClientApiCommand::Worktrees { Workspace })),
            );
        }
    }
    fn RemoveWorktree(&mut self, Worktree: String, Discard: bool) {
        self.Spawn(
            Request::WorktreeRemoved,
            Command::ClientApi(Box::new(ClientApiCommand::RemoveWorktree {
                Worktree,
                Request: ArmillaryProtocol::WorktreeRemoveRequest {
                    DiscardChanges: Some(Discard),
                },
            })),
        );
    }
    fn JobCommand(&mut self, Args: &[&str]) -> Result<Handled> {
        match Args {
            ["List"] => self.OpenTasks(),
            ["Get", Id] => self.OpenJob((*Id).into()),
            ["Notice", Id] => {
                let Session = self.SelectedSession()?;
                let Id = (*Id).to_owned();
                self.Spawn(
                    Request::Input(InputRequest::JobNotice(Session.clone(), Id.clone())),
                    Command::Job(crate::Ports::JobCommand::Notice { Session, Id }),
                );
            }
            ["Terminal", Id] => self.OpenTerminal((*Id).into())?,
            ["Cancel", Id] => self.CancelJob((*Id).into()),
            ["Reconcile", Id, Path] => {
                let Session = self.SelectedSession()?;
                self.ReconcileJob(Session, (*Id).into(), (*Path).into());
            }
            _ => return Err(Failure::New("Terminal.Command", "Invalid terminal command")),
        }
        Ok(Handled::Clear)
    }
    fn WorkflowCommand(&mut self, Args: &[&str]) -> Result<Handled> {
        match Args {
            ["Activity", Id, Path] => self.OpenActivity((*Id).into(), (*Path).into())?,
            ["Resume", Id] => self.ResumeWorkflow((*Id).into()),
            ["Signal", Id, Path] => {
                let Session = self.SelectedSession()?;
                self.SignalWorkflow(Session, (*Id).into(), (*Path).into());
            }
            ["Reconcile", Id, Sequence, Path] => {
                let Session = self.SelectedSession()?;
                let Sequence = Sequence
                    .parse::<u64>()
                    .map_err(|_| Failure::New("Argument.Sequence", "Invalid activity sequence"))?;
                self.ReconcileWorkflow(Session, (*Id).into(), Sequence, (*Path).into());
            }
            _ => return Err(Failure::New("Terminal.Command", "Invalid terminal command")),
        }
        Ok(Handled::Clear)
    }
    fn CronTextCommand(&mut self, Text: &str, Args: &[&str]) -> Result<Handled> {
        match Args {
            ["List"] => {
                self.CronHistory = false;
                self.OpenCrons();
            }
            ["Create", ..] if Args.len() > 1 => {
                self.CreateCron(Some(crate::Crons::Request(
                    Remainder(Text, &["/cron", "Create"]).as_bytes(),
                )?))?;
                return Ok(Handled::Keep);
            }
            ["Retry"] => {
                self.CreateCron(None)?;
                return Ok(Handled::Keep);
            }
            ["Get", Id] => self.CronCommand("Get", Id, None)?,
            ["Delete", Id] => self.CronCommand("Delete", Id, None)?,
            ["Decide", Id, Action] => {
                let Action = ["Run", "Skip"]
                    .into_iter()
                    .find(|Name| Name.eq_ignore_ascii_case(Action))
                    .ok_or_else(|| Failure::New("Terminal.Command", "Invalid terminal command"))?;
                self.CronCommand("Decide", Id, Some(Action))?
            }
            ["Fires", Id] => self.CronCommand("Fires", Id, None)?,
            ["Fires", Id, Before] => self.CronCommand("Fires", Id, Some(Before))?,
            _ => return Err(Failure::New("Terminal.Command", "Invalid terminal command")),
        }
        Ok(Handled::Clear)
    }
    pub(super) fn SelectedSession(&self) -> Result<String> {
        self.Session
            .clone()
            .ok_or_else(|| Failure::New("Argument.Session", "Select a Session"))
    }
    fn SignalWorkflow(&mut self, Session: String, Id: String, Path: String) {
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            let Result = async {
                let Bytes = tokio::fs::read(Path)
                    .await
                    .map_err(|Error| Failure::New("Argument.File", Error.to_string()))?;
                let Request = crate::Waits::Request(&Bytes)?;
                let Result = Client
                    .Request(Command::Job(JobCommand::SignalWorkflow {
                        Session: Session.clone(),
                        Id: Id.clone(),
                        Request: Box::new(Request.clone()),
                    }))
                    .await?;
                crate::Waits::ValidateResponse(&Result, &Request)?;
                Client
                    .Request(Command::Job(JobCommand::Get {
                        Session: Session.clone(),
                        Id: Id.clone(),
                    }))
                    .await
            }
            .await;
            Reply {
                Request: Request::JobChanged(Session, Id),
                Result,
            }
        });
    }
    fn ReconcileWorkflow(&mut self, Session: String, Id: String, Sequence: u64, Path: String) {
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            let Result = async {
                let Bytes = tokio::fs::read(Path)
                    .await
                    .map_err(|Error| Failure::New("Argument.File", Error.to_string()))?;
                if Bytes.len() > 131072 {
                    return Err(Failure::New("Argument.File", "Request exceeds 128 KiB"));
                }
                let Request: Value = serde_json::from_slice(&Bytes)
                    .map_err(|Error| Failure::New("Argument.Json", Error.to_string()))?;
                ValidateDocument("WorkflowReconcileRequest", &Request)
                    .map_err(|Error| Failure::New("Argument.Json", Error))?;
                let Activity = Client
                    .Request(Command::Job(JobCommand::ReconcileWorkflowActivity {
                        Session: Session.clone(),
                        Id: Id.clone(),
                        Sequence,
                        Request: Box::new(
                            serde_json::from_value(Request).expect("Validated request"),
                        ),
                    }))
                    .await?;
                ValidateDocument("WorkflowActivity", &Activity)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                Client
                    .Request(Command::Job(JobCommand::Get {
                        Session: Session.clone(),
                        Id: Id.clone(),
                    }))
                    .await
            }
            .await;
            Reply {
                Request: Request::JobChanged(Session, Id),
                Result,
            }
        });
    }
    fn ReconcileJob(&mut self, Session: String, Id: String, Path: String) {
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            let Result = async {
                let Bytes = tokio::fs::read(Path)
                    .await
                    .map_err(|Error| Failure::New("Argument.File", Error.to_string()))?;
                if Bytes.len() as u64 > ArmillaryProtocol::LimitRequestBytes {
                    return Err(Failure::New("Argument.File", "Request exceeds 1 MiB"));
                }
                let Request = serde_json::from_slice(&Bytes)
                    .map_err(|Error| Failure::New("Argument.Json", Error.to_string()))?;
                Client
                    .Request(Command::Job(JobCommand::Reconcile {
                        Session: Session.clone(),
                        Id: Id.clone(),
                        Request,
                    }))
                    .await
            }
            .await;
            Reply {
                Request: Request::JobChanged(Session, Id),
                Result,
            }
        });
    }
    /// Escape twice within a second ends a Run that uses a phone or computer.
    fn EndDeviceWork(&mut self) {
        let Now = Instant::now();
        let Last = self.EscapedAt.take();
        if !matches!(self.Dialog, Dialog::None) {
            return;
        }
        let Twice = Last.is_some_and(|Last| Now.duration_since(Last) <= Duration::from_secs(1));
        if !Twice {
            self.EscapedAt = Some(Now);
        } else if self.ActiveRun().is_some()
            && self
                .Conversation()
                .is_ok_and(|Conversation| Conversation.Model().OperatesDevice())
        {
            self.Cancel();
        }
    }
    fn Cancel(&mut self) {
        if let Some(Id) = self
            .ActiveRun()
            .and_then(|Run| Run["Id"].as_str())
            .map(String::from)
        {
            self.Spawn(
                Request::Operation,
                Command::Session(SessionCommand::Cancel(Id)),
            );
        } else {
            self.Notice = self.Locale.T(M::TuiNoRun);
        }
    }
    fn History(&mut self, Previous: bool) {
        if self.Draft.History.is_empty() {
            return;
        }
        let Index = if Previous {
            match self.HistoryIndex {
                Some(Current) => Current.saturating_sub(1),
                None => {
                    self.HistorySaved = self.Editor.Buffer.Text.clone();
                    self.Draft.History.len() - 1
                }
            }
        } else {
            self.HistoryIndex
                .map_or(self.Draft.History.len(), |Current| Current + 1)
        };
        if Index >= self.Draft.History.len() {
            self.HistoryIndex = None;
            self.Editor.Replace(self.HistorySaved.clone());
        } else {
            self.HistoryIndex = Some(Index);
            self.Editor.Replace(self.Draft.History[Index].clone());
        }
    }
    pub(super) fn Key(&mut self, mut Key: KeyEvent) -> Result<bool> {
        if Key.kind != KeyEventKind::Press {
            return Ok(false);
        }
        if Key.code == KeyCode::Char('h') && Key.modifiers == KeyModifiers::CONTROL {
            Key = KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE);
        }
        if self.Keys.Action(Key) == Some(Action::Quit) {
            return Ok(self.ActionKey(Action::Quit)? == Some(true));
        }
        if matches!(self.Dialog, Dialog::Terminal) {
            return self.TerminalKey(Key);
        }
        if matches!(self.Dialog, Dialog::GatewaySecret) {
            return self.SecretKey(Key);
        }
        if self.Prefix {
            self.Prefix = false;
            if !(Key.modifiers - KeyModifiers::SHIFT).is_empty() {
                return Ok(false);
            }
            if Key.code != KeyCode::Esc && !self.WorkbenchKey(Key)? {
                self.Notice = self.Locale.T(M::WorkbenchKeys);
            } else if self.Notice == self.Locale.T(M::WorkbenchPrefix) {
                self.Notice.clear();
            }
            return Ok(false);
        }
        if matches!(self.Dialog, Dialog::None) {
            if self.Keys.Action(Key) == Some(Action::Workbench) {
                self.Prefix = true;
                self.Notice = self.Locale.T(M::WorkbenchPrefix);
                return Ok(false);
            }
            if self.Sidebar.is_some() {
                if Key.modifiers.is_empty() {
                    self.SidebarKey(Key.code)?;
                }
                return Ok(false);
            }
        }
        if self.Suggesting()
            && Key.modifiers.is_empty()
            && self.PasteUntil.is_none_or(|Until| Instant::now() >= Until)
            && self.ChoiceKey(Key.code)?
        {
            return Ok(false);
        }
        if matches!(self.Dialog, Dialog::None)
            && (Key.modifiers - KeyModifiers::SHIFT).is_empty()
            && let Some(Vim) = &mut self.Vim
            && Vim.Key(&mut self.Editor, Key, self.InputWidth)
        {
            self.HideSuggestions = true;
            self.MenuSelection = None;
            self.Persist()?;
            return Ok(false);
        }
        if Key.code == KeyCode::Esc && Key.modifiers.is_empty() {
            self.EndDeviceWork();
            self.HideSuggestions = true;
            self.MenuSelection = None;
            self.DialogScroll = 0;
            self.Dialog = match self.Dialog {
                Dialog::Menu => self
                    .MenuParent
                    .take()
                    .map_or(Dialog::None, |Parent| *Parent),
                Dialog::CancelJob(_) => Dialog::Job,
                Dialog::DraftObjects => {
                    self.Selected = self
                        .DraftKind
                        .take()
                        .ok_or_else(|| Failure::New("Terminal.State", "Missing draft kind"))?;
                    Dialog::DraftKinds
                }
                Dialog::ModelEditor if self.DraftKind.is_some() => Dialog::DraftObjects,
                Dialog::DraftKinds => {
                    self.DraftKind = None;
                    Dialog::None
                }
                Dialog::Job => Dialog::Tasks,
                Dialog::NewWorkspace(ref R) => {
                    self.Selected = self
                        .CreationRecipes
                        .iter()
                        .position(|Entry| Entry == R)
                        .ok_or_else(|| Failure::New("Terminal.State", "Missing selected recipe"))?;
                    Dialog::NewRecipe
                }
                Dialog::NewRecipe if self.CreationFromJump => Dialog::Sessions,
                Dialog::WorktreeRemove(_) => Dialog::Worktrees,
                _ => Dialog::None,
            };
            return Ok(false);
        }
        if !matches!(self.Dialog, Dialog::None) {
            if self.Keys.Action(Key) == Some(Action::Menu)
                && !matches!(
                    self.Dialog,
                    Dialog::Approval(_)
                        | Dialog::Dialogue(_)
                        | Dialog::Resolution
                        | Dialog::Close
                        | Dialog::Delete
                        | Dialog::WorktreeRemove(_)
                        | Dialog::CancelJob(_)
                )
            {
                self.OpenMenu();
                return Ok(false);
            }
            if matches!(self.Dialog, Dialog::Menu) {
                self.MenuKey(Key)?;
            } else if matches!(self.Dialog, Dialog::Sessions) {
                self.SessionsKey(Key)?;
            } else if Key.modifiers.is_empty()
                || (Key.modifiers == KeyModifiers::SHIFT
                    && matches!(self.Dialog, Dialog::Dialogue(_)))
            {
                self.DialogKey(Key.code)?;
            }
            return Ok(false);
        }
        if Key.code == KeyCode::BackTab {
            self.CycleApprovalMode();
            return Ok(false);
        }
        if Key.modifiers.is_empty() && self.ShortcutKey(Key.code) {
            return Ok(false);
        }
        if let Some(Action) = self.Keys.Action(Key) {
            if let Some(Quit) = self.ActionKey(Action)? {
                return Ok(Quit);
            }
        } else {
            self.EditKey(Key)?;
        }
        self.Persist()?;
        Ok(false)
    }
    pub(super) fn DialogKey(&mut self, Code: KeyCode) -> Result<()> {
        if Code == KeyCode::PageUp {
            self.DialogScroll = self.DialogScroll.saturating_sub(10);
            return Ok(());
        }
        if Code == KeyCode::PageDown {
            self.DialogScroll = self.DialogScroll.saturating_add(10);
            return Ok(());
        }
        if matches!(self.Dialog, Dialog::Phones(_)) {
            self.DialogScroll = 0;
            self.PhoneKey(Code);
            return Ok(());
        }
        if matches!(self.Dialog, Dialog::Tasks | Dialog::Job | Dialog::Activity) {
            self.TaskKey(Code);
            return Ok(());
        }
        if matches!(self.Dialog, Dialog::Inputs) {
            let Ids = self.InputIds();
            match Code {
                KeyCode::Up => self.InputSelected = self.InputSelected.saturating_sub(1),
                KeyCode::Down => {
                    self.InputSelected = (self.InputSelected + 1).min(Ids.len().saturating_sub(1))
                }
                KeyCode::Char('w') if self.Jobs.is_empty() => {
                    if let Some(Id) = Ids.get(self.InputSelected) {
                        self.WithdrawInput(Id.clone())?;
                    }
                }
                _ => (),
            }
            return Ok(());
        }
        match &self.Dialog {
            Dialog::Settings => self.SettingsKey(Code)?,
            Dialog::Theme(Index) => match Code {
                KeyCode::Up => self.Dialog = Dialog::Theme(Index.saturating_sub(1)),
                KeyCode::Down => self.Dialog = Dialog::Theme((Index + 1).min(Theme::All.len() - 1)),
                KeyCode::Enter => {
                    let Chosen = Theme::All[*Index];
                    Chosen.Save(&self.Directory)?;
                    self.Theme = Chosen;
                    self.Dialog = Dialog::None;
                }
                _ => {}
            },
            Dialog::Language(Index) => {
                let Index = *Index;
                match Code {
                    KeyCode::Up => self.Dialog = Dialog::Language(Index.saturating_sub(1)),
                    KeyCode::Down => {
                        let Last = crate::Registry::Languages.len() - 1;
                        self.Dialog = Dialog::Language((Index + 1).min(Last));
                    }
                    KeyCode::Enter => {
                        self.ChooseLanguage(Index);
                        self.Dialog = Dialog::None;
                    }
                    _ => {}
                }
            }
            Dialog::ColorMode(Index) => {
                let Index = *Index;
                match Code {
                    KeyCode::Up => self.Dialog = Dialog::ColorMode(Index.saturating_sub(1)),
                    KeyCode::Down => {
                        let Last = crate::Terminal::Preferences::ColorModes.len() - 1;
                        self.Dialog = Dialog::ColorMode((Index + 1).min(Last));
                    }
                    KeyCode::Enter => {
                        self.ChooseColorMode(Index)?;
                        self.Dialog = Dialog::None;
                    }
                    _ => {}
                }
            }
            Dialog::NewRecipe | Dialog::NewWorkspace(_) => self.CreationKey(Code)?,
            Dialog::DraftKinds | Dialog::DraftObjects => self.DraftChoiceKey(Code)?,
            Dialog::ModelEditor if Code == KeyCode::Char('v') => {
                self.ModelEditorCommand("/draft Validate")?;
            }
            Dialog::ModelEditor if Code == KeyCode::Char('g') => {
                self.ModelEditorCommand("/draft Get")?;
            }
            Dialog::CancelJob(Id) if Code == KeyCode::Char('y') => {
                let Id = Id.clone();
                self.Dialog = Dialog::Job;
                self.CancelJob(Id);
            }
            Dialog::Worktrees => match Code {
                KeyCode::Up => self.Selected = self.Selected.saturating_sub(1),
                KeyCode::Down => {
                    self.Selected = (self.Selected + 1).min(self.Worktrees.len().saturating_sub(1))
                }
                // Only a ready worktree that no open Session holds can be removed.
                KeyCode::Char('r' | 'R') => {
                    if let Some(View) = self.Worktrees.get(self.Selected).filter(|View| {
                        View.State == ArmillaryProtocol::WorktreeState::Ready
                            && View.SessionId.is_none()
                    }) {
                        let Clean = View
                            .Changes
                            .as_ref()
                            .is_some_and(|Changes| Changes.Files == 0 && Changes.Commits == 0);
                        if Clean {
                            let Id = View.Id.clone();
                            self.RemoveWorktree(Id, false);
                        } else {
                            self.Dialog = Dialog::WorktreeRemove(Box::new(View.clone()));
                        }
                    }
                }
                _ => {}
            },
            Dialog::WorktreeRemove(View) => {
                if let KeyCode::Char('y' | 'Y') = Code {
                    let Id = View.Id.clone();
                    self.RemoveWorktree(Id, true);
                    self.Dialog = Dialog::Worktrees;
                }
            }
            Dialog::Resolution => match Code {
                KeyCode::Char('u') => self.Resolve("Unknown", None),
                KeyCode::Char('a') => self.Resolve("Applied", None),
                KeyCode::Char('n') => self.Resolve("NotApplied", None),
                _ => {}
            },
            Dialog::Dialogue(_) => self.DialogueKey(Code)?,
            Dialog::Approval(Approval) => {
                let Remember = match Code {
                    KeyCode::Char('s') => Some("Session"),
                    KeyCode::Char('w') => Some("Workspace"),
                    _ => None,
                }
                .filter(|_| Approval.get("SuggestedRules").is_some());
                if Remember.is_some() || matches!(Code, KeyCode::Char('a' | 'd')) {
                    let Shown = Approval.clone();
                    let Decision = if Code == KeyCode::Char('d') {
                        "Deny"
                    } else {
                        "Approve"
                    };
                    let Command = ArmillaryClientOrchestration::Sessions::DecideShown(
                        self.Conversation().ok(),
                        &Shown,
                        Decision,
                        Remember.map(str::to_owned),
                    )?;
                    self.Spawn(Request::Operation, Command);
                    self.Dialog = Dialog::None;
                }
            }
            Dialog::Picker(Picker) => {
                let Last = Picker.Rows.len().saturating_sub(1);
                match Code {
                    KeyCode::Up => {
                        let Index = Picker.Index.saturating_sub(1);
                        self.PickerIndex(Index);
                    }
                    KeyCode::Down => {
                        let Index = (Picker.Index + 1).min(Last);
                        self.PickerIndex(Index);
                    }
                    KeyCode::Enter if self.Jobs.is_empty() => {
                        if let Some((_, Command)) = Picker.Rows.get(Picker.Index) {
                            let Command = Command.clone();
                            self.Dialog = Dialog::None;
                            self.FromMenu = true;
                            let Result = self.CommandText(&Command);
                            self.FromMenu = false;
                            Result?;
                        }
                    }
                    _ => {}
                }
            }
            Dialog::Delete if self.Jobs.is_empty() && Code == KeyCode::Char('y') => {
                self.Dialog = Dialog::None;
                self.DeleteSession()?;
            }
            Dialog::Close if self.Jobs.is_empty() && Code == KeyCode::Char('y') => {
                if let Some(Session) = &self.Session {
                    self.Spawn(
                        Request::Operation,
                        ArmillaryClientOrchestration::Sessions::Lifecycle(
                            Session.clone(),
                            "Close".into(),
                        ),
                    );
                    self.Dialog = Dialog::None;
                }
            }
            _ => {}
        }
        Ok(())
    }
    // Returns whether the key was a fixed shortcut that opens a dialog or scrolls the transcript.
    fn ShortcutKey(&mut self, Code: KeyCode) -> bool {
        match Code {
            KeyCode::F(1) => {
                self.Dialog = Dialog::Help;
                self.DialogScroll = 0;
            }
            KeyCode::F(2) => {
                self.OpenSessions();
            }

            KeyCode::F(7) if self.Session.is_none() => self.OpenSessions(),
            KeyCode::F(7) => self.OpenTasks(),
            KeyCode::F(6) => {
                if let Some(Approval) = self.PendingApproval() {
                    self.OpenApproval(json!(Approval));
                } else if !self.OpenResolution() {
                    self.Notice = self.Locale.T(M::TuiNoApproval);
                }
            }
            // The Host overview in the focused pane scrolls from its top.
            KeyCode::PageUp | KeyCode::PageDown if self.OverviewFocused() => {
                self.OverviewScroll = if Code == KeyCode::PageDown {
                    self.OverviewScroll.saturating_add(10)
                } else {
                    self.OverviewScroll.saturating_sub(10)
                };
            }
            KeyCode::PageUp => {
                self.Scroll = self
                    .Scroll
                    .saturating_add(10)
                    .min(self.TranscriptLength().saturating_sub(1));
            }
            KeyCode::PageDown => self.Scroll = self.Scroll.saturating_sub(10),
            _ => return false,
        }
        true
    }
    // Returns the quit decision when the action itself settled the draft; otherwise the caller persists.
    fn ActionKey(&mut self, Action: Action) -> Result<Option<bool>> {
        match Action {
            Action::Retry if !self.Jobs.is_empty() => self.Notice = self.Locale.T(M::TuiBusy),
            Action::Send if self.PasteUntil.is_some_and(|Until| Instant::now() < Until) => {
                // Where a paste comes key by key, the end of a line in it is this key.
                if cfg!(windows) {
                    self.PasteUntil = Some(Instant::now() + Duration::from_millis(200));
                    if !self.Editor.Insert("\n") {
                        return Err(Failure::New("Terminal.Limit", "Paste too large"));
                    }
                }
                self.Notice = self.Locale.T(M::TuiPaste);
            }
            Action::Menu => self.OpenMenu(),
            Action::Inputs if self.Session.is_some() => self.OpenInputs(),
            Action::Inputs => self.OpenSessions(),
            Action::Newline => {
                if !self.Editor.Insert("\n") {
                    return Err(Failure::New("Terminal.Limit", "Input too large"));
                }
            }
            Action::Send => {
                if self.Editor.Buffer.Text.starts_with('/')
                    && !self.Editor.Buffer.Text.starts_with("//")
                {
                    // Session navigation can supersede an earlier read. Other commands
                    // retain their existing protection against repeated mutations.
                    let Text = crate::App::Spelling::Slash(self.Editor.Buffer.Text.trim());
                    if !self.Jobs.is_empty()
                        && !matches!(
                            Text.as_str(),
                            "/session List" | "/session Create" | "/session Context"
                        )
                        && !Text.starts_with("/session Select ")
                    {
                        self.Notice = self.Locale.T(M::TuiBusy);
                        return Ok(None);
                    }
                    return self.Command().map(Some);
                }
                if self.Selecting || self.Creating {
                    self.Notice = self.Locale.T(M::TuiBusy);
                } else if self.Session.is_none() && self.Folder.is_some() {
                    // Started in a folder: the lobby creates a Session there, with what was typed.
                    self.Submit(false)?;
                } else if self.Session.is_none() || self.Viewing() != self.Session.as_deref() {
                    self.OpenSessions();
                } else if self.Pending && !self.Jobs.is_empty() {
                    self.Notice = self.Locale.T(M::TuiBusy);
                } else {
                    self.Submit(false)?;
                }
            }
            Action::Retry => self.Submit(true)?,
            Action::Cancel => self.Cancel(),
            Action::Clear => self.Editor.Replace(String::new()),
            Action::Previous => self.History(true),
            Action::Next => self.History(false),
            Action::Undo => self.Editor.Undo(),
            Action::Redo => self.Editor.Redo(),
            Action::Reasoning => {
                self.Details = !self.Details;
                self.Invalidate();
            }
            Action::Follow => self.Scroll = 0,
            // The prefix is taken before actions.
            Action::Workbench => self.Prefix = true,
            Action::Quit => {
                self.Persist()?;
                return Ok(Some(true));
            }
        }
        Ok(None)
    }
    fn EditKey(&mut self, Key: KeyEvent) -> Result<()> {
        self.HideSuggestions = false;
        self.MenuSelection = None;
        match Key.code {
            KeyCode::Char(Character)
                if !Key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                if !self.Editor.Insert(&Character.to_string()) {
                    return Err(Failure::New("Terminal.Limit", "Input too large"));
                }
                self.HistoryIndex = None;
            }

            KeyCode::Left => self.Editor.Left(),
            KeyCode::Right => self.Editor.Right(),
            KeyCode::Up => self.Editor.Vertical(false, self.InputWidth),
            KeyCode::Down => self.Editor.Vertical(true, self.InputWidth),
            KeyCode::Home => self.Editor.Home(),
            KeyCode::End => self.Editor.End(),
            KeyCode::Backspace => self.Editor.Backspace(),
            KeyCode::Delete => self.Editor.Delete(),
            _ => {}
        }
        Ok(())
    }
}
