mod actions;
mod agents;
mod approvalMode;
mod candidates;
mod crons;
mod dialogue;
mod events;
mod export;
mod fork;
mod gateway;
mod inputs;
mod mcp;
mod menu;
mod modelEditor;
mod permissionRules;
mod projection;
mod research;
mod sessionSettings;
mod setup;
pub(crate) use sessionSettings::{SettingsRow, controlName, valueText};
mod tasks;
mod terminalJob;
use terminalJob::TerminalReply;
mod workbench;
use super::{
    Selection,
    editor::Editor,
    ioError,
    keys::{Action, Keys},
    store::{Draft, DraftStore},
    view::{Document, draw},
};
use crate::{
    Locale,
    app::{
        observation::{Observer, Update},
        submission::{Submission, stateDirectory},
    },
    messages::Message as M,
    ports::{ClientApiCommand, ClientPort, Command, HostCommand, JobCommand, SessionCommand},
    tools::ToolCatalog,
    transport::{Failure, Result, validateSnapshot},
};
use armillaryProtocol::{
    AttentionEvent, AttentionItem, RecipeSelection, SessionCreate, VersionRef, validate,
};
use crossterm::event::{
    Event, EventStream, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
pub(crate) use dialogue::Dialogue;
use futures_util::StreamExt;
pub(crate) use projection::SessionProjection;
use ratatui::{Terminal, backend::CrosstermBackend, layout::Rect};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    time::{Duration, Instant},
};
use tokio::{
    sync::mpsc,
    task::{JoinHandle, JoinSet},
};
#[derive(Clone)]
enum CandidateRequest {
    Listed(String, u64),
    Changed(String, Option<String>, u64),
}
#[derive(Clone)]
enum InputRequest {
    Listed(String),
    Sent(String, String),
    JobNotice(String, String),
    Withdrawn(String, String),
}
enum Request {
    Terminal(TerminalReply),
    Candidate(CandidateRequest),
    Input(InputRequest),
    Research(Option<String>),
    Mcp,
    Hooks,
    Gateway,
    ModelEditor,
    GatewaySecret,
    Agents(String),
    AgentChanged(String, Option<String>),
    Crons(String),
    CronCreated(String, String),
    Capabilities(String),
    Sessions,
    CreationCatalog(u64),
    DraftObjects(u64),
    Tasks(String, u64),
    Job(String, String, u64),
    JobChanged(String, String),
    Activity(String, String, String, u64, u64),
    Selected(u64, String),
    Snapshot(String),
    /// The snapshot of a Session a pane shows, for the follower of a generation.
    Follow(String, u64),
    /// A page of the attention list, after the given cursor.
    Attention(Option<String>),
    /// The history that says what a Session is about.
    Title(String),
    Seen,
    Usage,
    /// A command that works on the folder, as it was typed.
    Desk(String),
    /// The statistics of a period, told as the review of a year when there is one.
    Statistics(Option<i32>),
    Tools,
    Create,
    Fork,
    /// The name, tags or worktree of a Session changed.
    Labelled,
    Submit(String, String),
    /// A file imported for the next message of a Session, with its file name.
    Attached(String, String),
    /// The user's window for a model binding was saved; `None` returned it to auto.
    CompactionWindow(String, Option<u64>),
    /// The settings view of a Session and the controls its model offers.
    Settings(String),
    /// A Session's settings were published.
    SettingsSaved(String),
    PermissionRules,
    PermissionRuleRemoved,
    /// A Session's approval mode was set.
    ApprovalMode(String, armillaryProtocol::ApprovalMode),
    Operation,
    Worktrees,
    WorktreeRemoved,
}
struct Reply {
    request: Request,
    result: Result<Value>,
}
// Returns the text after the given leading whitespace-separated words of a terminal command.
fn remainder<'a>(text: &'a str, words: &[&str]) -> &'a str {
    // The caller has matched these words already; text without them has no remainder.
    words
        .iter()
        .fold(text, |rest, word| {
            rest.trim_start().strip_prefix(word).unwrap_or_default()
        })
        .trim_start()
}
pub(crate) enum Dialog {
    Theme(usize),
    Language(usize),
    ColorMode(usize),
    Terminal,
    Candidates,
    Research,
    Mcp,
    Hooks,
    Gateway,
    ModelEditor,
    GatewaySecret,
    Agents,
    Skills,
    Crons,
    Inputs,
    Capabilities,
    Context,
    /// The page in `App::page`.
    Page,
    /// The settings of the selected Session, one row each; `App::selected` is the row.
    Settings,
    None,
    Help,
    Menu,
    DraftKinds,
    DraftObjects,
    CancelJob(String),
    NewRecipe,
    NewWorkspace(RecipeSelection),
    Sessions,
    Tasks,
    Job,
    Activity,
    Approval(Value),
    /// A question or a plan that waits for the person.
    Dialogue(Box<Dialogue>),
    /// The calls of unknown outcome of the Run that waits for them.
    Resolution,
    PermissionRules,
    Close,
    /// The worktrees of `App::worktreeWorkspace`.
    Worktrees,
    /// Asks before removing a worktree whose work removal discards.
    WorktreeRemove(Box<armillaryProtocol::WorktreeView>),
}
/// Text a command opened.
pub(crate) struct Page {
    pub title: String,
    pub text: crate::present::Text,
    /// The tick its telling began at; none shows the whole text at once.
    pub told: Option<u64>,
}
/// What the Session list shows of one `SessionView`.
pub(crate) struct SessionRow {
    pub id: String,
    /// The `SessionView`, as the Session list shows it.
    pub view: Value,
}
/// The output of the open Job as read so far.
#[derive(Default)]
pub(crate) struct JobOutput {
    pub entries: Vec<armillaryProtocol::JobOutputChunk>,
    /// The sequence of the last chunk read; the next page is read after it.
    pub cursor: u64,
    pub complete: bool,
    pub truncated: bool,
}
pub(crate) struct App {
    pub terminalJob: Option<terminalJob::Panel>,
    terminalEpoch: u64,
    client: ClientPort,
    pub locale: Locale,
    pub host: String,
    pub local: bool,
    scope: String,
    directory: PathBuf,
    pub keys: Keys,
    pub editor: Editor,
    store: DraftStore,
    draft: Draft,
    historyIndex: Option<usize>,
    historySaved: String,
    pub session: Option<String>,
    /// Files imported for the next message, by Session, with their file names.
    attachments: Vec<(String, String, armillaryProtocol::ArtifactRef)>,
    /// Each Session a pane shows, with the selected one.
    followers: BTreeMap<String, workbench::Follower>,
    generation: u64,
    selectionEpoch: u64,
    selecting: bool,
    updates: mpsc::Receiver<workbench::Observed>,
    updateSender: mpsc::Sender<workbench::Observed>,
    pub workbench: crate::workbench::Workbench,
    layoutPath: PathBuf,
    _layoutLease: std::fs::File,
    layoutChanged: bool,
    /// The fault that made the saved layout unusable, shown once at start.
    layoutFault: Option<Failure>,
    /// The workbench prefix was pressed; the next key is the workbench's.
    prefix: bool,
    /// The area the panes of the selected tab take, as last drawn.
    pub paneArea: Rect,
    /// The attention items, most urgent first.
    pub attention: Vec<AttentionItem>,
    /// What the Sessions of the attention list are about, as far as known.
    pub titles: BTreeMap<String, String>,
    titlesAsked: std::collections::BTreeSet<String>,
    attentionCursor: Option<u64>,
    attentionStream: Option<workbench::AbortOnDrop>,
    attentionRetry: Option<Instant>,
    attentionEvents: mpsc::Receiver<Result<Option<AttentionEvent>>>,
    attentionSender: mpsc::Sender<Result<Option<AttentionEvent>>>,
    pub notices: crate::workbench::notification::Notices,
    /// The selected sidebar item while the sidebar holds the selection.
    pub sidebar: Option<usize>,
    pub page: Option<Page>,
    pub usageView: Option<Value>,
    usageBusy: bool,
    pub sessions: Vec<SessionRow>,
    pub worktrees: Vec<armillaryProtocol::WorktreeView>,
    /// The workspace whose worktrees the list shows.
    pub worktreeWorkspace: Option<String>,
    pub selected: usize,
    menuParent: Option<Box<Dialog>>,
    fromMenu: bool,
    pub menuQuery: String,
    pub menuSelection: Option<usize>,
    pub hideSuggestions: bool,
    pub creationRecipes: Vec<RecipeSelection>,
    pub creationWorkspaces: Vec<String>,
    pub draftObjects: Vec<VersionRef>,
    pub draftKind: Option<usize>,
    draftEpoch: u64,
    creationEpoch: u64,
    creating: bool,
    pub capabilities: Option<Value>,
    /// The `SessionSettingsView` the settings dialog read.
    pub settingsView: Option<Value>,
    pub cronView: Option<Value>,
    pub agentView: Option<Value>,
    pub candidateView: Option<Value>,
    candidateQuery: Option<crate::ports::CandidateCommand>,
    candidateEpoch: u64,
    pub gatewayView: Option<Value>,
    pub modelEditorView: Option<Value>,
    modelEditorBusy: bool,
    pub mcpView: Option<Value>,
    pub hooksView: Option<Value>,
    pub permissionRulesView: Option<Value>,
    pub researchView: Option<crate::research::View>,
    researchBusy: bool,
    /// Empty until the Host has answered with its tool definitions.
    pub(super) tools: ToolCatalog,
    mcpBusy: bool,
    gatewayBusy: bool,
    pub(super) gatewaySecret: gateway::SecretInput,
    agentQuery: Option<crate::ports::AgentCommand>,
    cronHistory: bool,
    pub inputList: Option<Value>,
    pub inputSelected: usize,
    pub taskList: Vec<Value>,
    pub taskDetail: Option<Value>,
    pub taskOutput: JobOutput,
    pub activity: Option<Value>,
    pub activityPath: Option<String>,
    activityAfter: u64,
    pub taskSelected: usize,
    taskId: Option<String>,
    taskEpoch: u64,
    taskBefore: Option<u64>,
    taskNext: Option<u64>,
    pub dialog: Dialog,
    pub dialogScroll: usize,
    /// The question shown last without being asked for.
    asked: Option<String>,
    pub scroll: usize,
    /// Whether conversations show reasoning and the details of tool work.
    pub details: bool,
    pub pending: bool,
    pub notice: String,
    pub tick: u64,
    /// The sky clock: where it is observed from, the colour depth it is drawn in, the clock it reads,
    /// and its pictures of the current moment.
    pub location: crate::sky::Location,
    pub depth: crate::present::Depth,
    pub(super) theme: super::theme::Theme,
    pub(super) preferences: super::preferences::Preferences,
    /// The Vim keys of the message input, when they are on.
    pub(super) vim: Option<super::vim::Vim>,
    pub(super) statusLine: super::preferences::StatusLine,
    pub clock: fn() -> crate::sky::ephemeris::Moment,
    pub sky: super::skyClock::Kept,
    /// The seed of the lots that cast the stage in front of the sky clock;
    /// none shows the sky alone.
    pub stageSeed: Option<u64>,
    /// The elements kept off the stage.
    pub stageWithout: Vec<crate::sky::stage::Element>,
    pub stageLimits: crate::sky::stage::Limits,
    /// The Session selected last on this Host before the interface opened,
    /// which `/session select .` returns to from the lobby.
    pub lastSession: Option<String>,
    /// The address of the Host's web console, which links to pictures begin with.
    pub web: Option<String>,
    /// The folder of this computer the interface was started in.
    pub folder: Option<armillaryProtocol::Folder>,
    pub(super) connection: Option<tokio::sync::watch::Receiver<bool>>,
    /// The message that waits for the Session being created for it.
    firstMessage: Option<String>,
    createdSession: Option<String>,
    /// The automatic updates of this client.
    pub(super) update: Option<crate::app::Updates>,
    /// Reports the state of the interface to herdr inside one of its panes.
    pub(super) herdr: Option<super::herdr::Reporter>,
    jobs: JoinSet<Reply>,
    pasteUntil: Option<Instant>,
    pub inputWidth: usize,
}
fn terminal(state: &str) -> bool {
    matches!(
        state,
        "completed" | "failed" | "cancelled" | "interrupted" | "reconcileRequired"
    )
}
impl App {
    pub fn new(
        client: ClientPort,
        language: &str,
        scope: &str,
        host: &str,
        keys: Keys,
        initialSession: Option<&str>,
    ) -> Result<Self> {
        let directory = crate::app::state::stateHome()?.join("terminal");
        Self::newIn(
            client,
            language,
            scope,
            host,
            keys,
            directory,
            initialSession,
        )
    }
    pub(crate) fn newIn(
        client: ClientPort,
        language: &str,
        scope: &str,
        host: &str,
        keys: Keys,
        directory: PathBuf,
        initialSession: Option<&str>,
    ) -> Result<Self> {
        let theme = super::theme::Theme::load(&directory);
        let preferences = super::preferences::Preferences::load(&directory);
        let preferencesFault = preferences.as_ref().err().cloned();
        let preferences = preferences.unwrap_or_default();
        let (store, draft) = match initialSession {
            Some(id) => DraftStore::open(&directory, scope, id)?,
            None => DraftStore::lobby(&directory, scope)?,
        };
        let editor = Editor::new(draft.text.clone());
        let (layoutPath, layoutLease) = Self::windowLayout(&directory, scope)?;
        let (workbench, layoutFault) = Self::openWorkbench(&layoutPath);
        let (updateSender, updates) = mpsc::channel(256);
        let (attentionSender, attentionEvents) = mpsc::channel(64);
        Ok(Self {
            terminalJob: None,
            terminalEpoch: 0,
            local: client.isLocal(),
            client,
            locale: Locale::new(language),
            host: host.into(),
            scope: scope.into(),
            directory,
            keys,
            editor,
            store,
            draft,
            historyIndex: None,
            historySaved: String::new(),
            session: initialSession.map(String::from),
            followers: BTreeMap::new(),
            generation: 0,
            selectionEpoch: 0,
            selecting: false,
            updates,
            updateSender,
            workbench,
            layoutPath,
            _layoutLease: layoutLease,
            layoutChanged: false,
            layoutFault: layoutFault
                .or_else(|| theme.as_ref().err().cloned())
                .or(preferencesFault),
            prefix: false,
            paneArea: Rect::default(),
            attention: Vec::new(),
            titles: BTreeMap::new(),
            titlesAsked: std::collections::BTreeSet::new(),
            attentionCursor: None,
            attentionStream: None,
            attentionRetry: None,
            attentionEvents,
            attentionSender,
            notices: Default::default(),
            sidebar: None,
            page: None,
            usageView: None,
            usageBusy: false,
            sessions: Vec::new(),
            worktrees: Vec::new(),
            worktreeWorkspace: None,
            selected: 0,
            menuParent: None,
            fromMenu: false,
            menuQuery: String::new(),
            menuSelection: None,
            hideSuggestions: false,
            creationRecipes: Vec::new(),
            creationWorkspaces: Vec::new(),
            draftObjects: Vec::new(),
            draftKind: None,
            draftEpoch: 0,
            creationEpoch: 0,
            creating: false,
            capabilities: None,
            settingsView: None,
            cronView: None,
            agentView: None,
            candidateView: None,
            candidateQuery: None,
            candidateEpoch: 0,
            gatewayView: None,
            modelEditorView: None,
            modelEditorBusy: false,
            mcpView: None,
            hooksView: None,
            permissionRulesView: None,
            researchView: None,
            researchBusy: false,
            tools: ToolCatalog::default(),
            mcpBusy: false,
            gatewayBusy: false,
            gatewaySecret: gateway::SecretInput::default(),
            agentQuery: None,
            cronHistory: false,
            inputList: None,
            inputSelected: 0,
            taskList: vec![],
            taskDetail: None,
            taskOutput: JobOutput::default(),
            activity: None,
            activityPath: None,
            activityAfter: 0,
            taskSelected: 0,
            taskId: None,
            taskEpoch: 0,
            taskBefore: None,
            taskNext: None,
            dialog: Dialog::None,
            dialogScroll: 0,
            asked: None,
            scroll: 0,
            details: false,
            pending: false,
            notice: String::new(),
            attachments: Vec::new(),
            tick: 0,
            location: crate::sky::GENEVA,
            theme: theme.unwrap_or(super::theme::Theme::Terminal),
            vim: preferences.vim.then(super::vim::Vim::default),
            depth: preferences.depth(),
            preferences,
            statusLine: super::preferences::StatusLine::default(),
            clock: super::skyClock::systemClock,
            sky: super::skyClock::Kept::default(),
            stageSeed: None,
            stageWithout: Vec::new(),
            stageLimits: crate::sky::stage::Limits::default(),
            web: None,
            folder: None,
            connection: None,
            firstMessage: None,
            createdSession: None,
            update: None,
            lastSession: None,
            herdr: None,
            jobs: JoinSet::new(),
            pasteUntil: None,
            inputWidth: 80,
        })
    }
    /// The text a fault is shown with: its message and its code.
    pub(crate) fn faultText(&self, error: &Failure) -> String {
        format!("{} [{}]", self.locale.error(error, &self.host), error.code)
    }
    /// Whether the folder a Session works in is out of reach.
    pub(crate) fn folderOffline(&self, session: &Value) -> bool {
        let Some(place) = session.get("folder") else {
            return false;
        };
        let here = self
            .folder
            .as_ref()
            .is_some_and(|folder| place["folder"]["computerId"] == folder.computerId);
        match &self.connection {
            Some(connection) if here => !*connection.borrow(),
            _ => place["online"] != true,
        }
    }
    /// Says that this client was updated, or why it was not.
    fn tellUpdate(&mut self) {
        match self.update.as_mut().and_then(crate::app::Updates::news) {
            Some(Ok(release)) => {
                self.notice = self.locale.t(M::UpdateInstalled { release: &release });
            }
            Some(Err(error)) => self.report(error),
            None => {}
        }
    }
    fn report(&mut self, error: Failure) {
        self.notice = self.faultText(&error);
        if matches!(self.dialog, Dialog::Terminal)
            && let Some(panel) = &mut self.terminalJob
        {
            panel.fault = self.notice.clone();
        }
    }
    fn spawn(&mut self, request: Request, command: Command) {
        let client = self.client.clone();
        self.jobs.spawn(async move {
            Reply {
                request,
                result: client.request(command).await,
            }
        });
    }
    fn persist(&mut self) -> Result<()> {
        let mut next = self.draft.clone();
        if self.session.is_none() && next.text != self.editor.buffer.text {
            next.transfer = None;
        }
        next.text = self.editor.buffer.text.clone();
        self.store.save(&next)?;
        self.draft = next;
        Ok(())
    }
    pub fn busy(&self) -> bool {
        !self.jobs.is_empty()
    }
    pub fn activeRun(&self) -> Option<&Value> {
        self.snapshot()?
            .get("runs")?
            .as_array()?
            .iter()
            .find(|run| !run["state"].as_str().is_some_and(terminal))
    }
    fn pendingApproval(&self) -> Option<Value> {
        self.snapshot()?
            .get("approvals")?
            .as_array()?
            .iter()
            .find(|approval| approval["status"] == "pending")
            .cloned()
    }
    /// The Run whose calls of unknown outcome keep the Session waiting.
    pub(crate) fn unresolvedRun(&self) -> Option<&Value> {
        self.snapshot()?
            .get("runs")?
            .as_array()?
            .iter()
            .find(|run| run["state"] == "reconcileRequired")
    }
    /// Reads the Session again, to show what its events leave out.
    fn refreshSnapshot(&mut self) {
        if let Some(id) = self.session.clone() {
            self.spawn(
                Request::Snapshot(id.clone()),
                Command::Session(SessionCommand::Snapshot(id)),
            );
        }
    }
    fn reply(&mut self, reply: Reply) -> Result<()> {
        let result = reply.result;
        if matches!(reply.request, Request::ModelEditor) {
            self.modelEditorBusy = false;
        }
        if matches!(reply.request, Request::Research(_)) {
            self.researchBusy = false;
        }
        if matches!(reply.request, Request::Mcp) {
            self.mcpBusy = false;
        }
        if matches!(reply.request, Request::Usage) {
            self.usageBusy = false;
        }
        if matches!(reply.request, Request::Gateway | Request::GatewaySecret) {
            self.gatewayBusy = false;
        }
        if let Request::Input(InputRequest::Withdrawn(session, id)) = &reply.request
            && self.session.as_deref() == Some(session)
            && result.as_ref().is_err_and(|error| {
                matches!(
                    error.code.as_str(),
                    "input.consumedConflict" | "input.notFound" | "input.notEditable"
                )
            })
        {
            let mut draft = self.draft.clone();
            draft.inputWithdrawals.retain(|pending| pending != id);
            self.store.save(&draft)?;
            self.draft = draft;
        }
        if let Request::Input(InputRequest::Sent(session, _))
        | Request::CronCreated(session, _)
        | Request::AgentChanged(session, _) = &reply.request
            && self.session.as_deref() == Some(session)
        {
            self.pending = self.candidatePending(session)?
                || self.agentPending(session)?
                || self.cronPending(session)?
                || self.inputPending(session)?
                || Submission::open(&stateDirectory()?, &self.scope, session)?
                    .pending()?
                    .is_some();
        }
        if let Request::Submit(owner, original) = &reply.request {
            if self.session.as_ref() != Some(owner) {
                result?;
                return Ok(());
            }
            if let Some(session) = &self.session {
                self.pending = self.candidatePending(session)?
                    || self.agentPending(session)?
                    || self.cronPending(session)?
                    || self.inputPending(session)?
                    || Submission::open(&stateDirectory()?, &self.scope, session)?
                        .pending()?
                        .is_some();
            }
            if result.is_ok() && self.editor.buffer.text == *original {
                self.editor.replace(String::new());
                self.persist()?;
            }
        }
        match reply.request {
            Request::Terminal(request) => self.terminalReply(request, result)?,
            Request::Candidate(request) => self.candidateReply(request, result)?,
            Request::Research(session) => {
                let value = result?;
                if self.session == session && matches!(self.dialog, Dialog::Research) {
                    let view: crate::research::View = serde_json::from_value(value)
                        .map_err(|error| Failure::new("protocol.invalid", error.to_string()))?;
                    self.researchView = Some(view);
                    self.notice = self.locale.t(M::ResearchTitle);
                }
            }
            Request::Mcp => {
                let value = result?;
                crate::mcp::validate(&value)?;
                self.mcpView = Some(value);
                self.notice = self.locale.t(M::McpTitle);
            }
            Request::PermissionRules => {
                self.permissionRulesView = Some(result?);
                self.notice = self.locale.t(M::PermissionRuleTitle);
            }
            Request::PermissionRuleRemoved => {
                result?;
                self.openPermissionRules();
            }
            Request::Hooks => {
                self.hooksView = Some(result?);
                self.notice = self.locale.t(M::HookTitle);
            }
            Request::ModelEditor => {
                let value = result?;
                self.modelEditorView = Some(value);
                self.notice = self.locale.t(M::RecipeEditorTitle);
            }
            Request::Gateway | Request::GatewaySecret => {
                let value = result?;
                self.gatewayView = Some(value);
                self.notice = self.locale.t(M::GatewayTitle);
            }
            request @ (Request::Agents(_) | Request::AgentChanged(_, _)) => {
                self.agentReply(request, result?)?
            }
            request @ (Request::Crons(_) | Request::CronCreated(_, _)) => {
                self.cronReply(request, result?)?
            }
            Request::Input(request) => self.inputReply(request, result?)?,
            Request::Capabilities(session) => {
                let value = result?;
                if self.session.as_deref() == Some(&session)
                    && matches!(self.dialog, Dialog::Capabilities)
                {
                    crate::composition::validate(&value, &session)?;
                    self.capabilities = Some(value);
                }
            }
            request @ (Request::Tasks(_, _)
            | Request::Job(_, _, _)
            | Request::JobChanged(_, _)
            | Request::Activity(_, _, _, _, _)) => self.taskReply(request, result?)?,
            Request::Sessions => {
                let value = result?;
                let sessions = value
                    .as_array()
                    .ok_or_else(|| Failure::new("protocol.invalid", "Invalid session list"))?;
                let mut rows = Vec::new();
                for session in sessions {
                    if let (Some(id), Some(name)) =
                        (session["id"].as_str(), session["name"].as_str())
                    {
                        self.titles.insert(id.into(), name.into());
                    }
                    validate("SessionView", session)
                        .map_err(|error| Failure::new("protocol.invalid", error))?;
                    rows.push(SessionRow {
                        id: crate::wire::text(session, "id")?.into(),
                        view: session.clone(),
                    });
                }
                if let Some(folder) = &self.folder {
                    // The Sessions of this folder stand first.
                    rows.sort_by_key(|row| row.view["workspaceId"] != folder.id);
                }
                self.sessions = rows;
                self.selected = self.selected.min(self.sessions.len().saturating_sub(1));
            }
            Request::Selected(epoch, id) if epoch == self.selectionEpoch => {
                self.selecting = false;
                let value = result?;
                validateSnapshot(&value, &id)?;
                self.setSnapshot(value)?;
                self.notice.clear();
                if self.createdSession.take().as_ref() == Some(&id)
                    && let Some(message) = self.firstMessage.take()
                {
                    self.editor.replace(message);
                    self.submit(false)?;
                }
            }
            Request::Selected(_, _) => {}
            Request::Snapshot(id) if self.session.as_ref() != Some(&id) => {}
            Request::Snapshot(id) => {
                // A refresh updates the conversation in place, including a background pane.
                self.admit(result?, &id)?;
                self.notice.clear();
            }
            Request::Follow(id, generation) => self.followed(&id, generation, result?)?,
            Request::Attention(after) => {
                let listed = result.and_then(|value| self.attentionListed(after, value));
                if let Err(error) = listed {
                    // The list is read again after a pause, as when its stream ends.
                    self.attentionRetry = Some(Instant::now() + Duration::from_secs(10));
                    return Err(error);
                }
            }
            // A title is optional: without one the list shows the Session's Recipe.
            Request::Title(session) => {
                if let Some(title) = result.ok().as_ref().and_then(workbench::titleOf) {
                    // A name the person gave stands before it.
                    self.titles.entry(session).or_insert(title);
                }
            }
            Request::Seen => {
                result?;
            }
            Request::Desk(line) => self.deskReply(&line, &result?)?,
            Request::Statistics(year) => self.statisticsReply(year, result?)?,
            Request::Usage => self.usageView = Some(result?),
            Request::Tools => {
                self.tools = ToolCatalog::parse(&result?)?;
                self.invalidate();
            }
            Request::DraftObjects(epoch) => {
                if epoch == self.draftEpoch && matches!(self.dialog, Dialog::DraftObjects) {
                    self.draftObjects = crate::wire::decode(&result?)?;
                }
            }
            Request::CreationCatalog(epoch) => {
                if epoch == self.creationEpoch && matches!(self.dialog, Dialog::NewRecipe) {
                    let (recipes, workspaces) = crate::wire::decode(&result?)?;
                    self.creationRecipes = recipes;
                    self.creationWorkspaces = workspaces;
                }
            }
            Request::Labelled => {
                let view = result?;
                let id = crate::wire::text(&view, "id")?;
                match view["name"].as_str() {
                    Some(name) => {
                        self.titles.insert(id.into(), name.into());
                    }
                    None => {
                        self.titles.remove(id);
                    }
                }
                let directory = view["worktree"]["name"]
                    .as_str()
                    .map_or_else(|| view["workspaceId"].as_str(), Some);
                let tags: Vec<_> = view["tags"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(|tag| format!("#{tag}"))
                    .collect();
                let named = self.titles.get(id).map(String::as_str);
                self.notice = named
                    .into_iter()
                    .chain(tags.iter().map(String::as_str))
                    .chain(directory)
                    .collect::<Vec<_>>()
                    .join(" · ");
                self.refreshSnapshot();
            }
            Request::Fork => {
                let reply = result?;
                let id = crate::wire::text(&reply, "session")?;
                self.notice = match reply.get("promptError").and_then(Value::as_str) {
                    Some(code) => self.locale.t(M::ForkPromptError { id, code }),
                    None => self.locale.t(M::ForkCreated { id }),
                };
            }
            Request::Create => {
                self.creating = false;
                let value = result?;
                validate("SessionView", &value)
                    .map_err(|error| Failure::new("protocol.invalid", error))?;
                let id = crate::wire::text(&value, "id")?.to_string();
                self.createdSession = Some(id.clone());
                self.chooseSession(id);
            }
            Request::Worktrees => {
                let list: armillaryProtocol::WorktreeList = crate::wire::decode(&result?)?;
                self.worktrees = list.items;
                self.selected = self.selected.min(self.worktrees.len().saturating_sub(1));
            }
            Request::WorktreeRemoved => {
                result?;
                self.listWorktrees();
            }
            Request::CompactionWindow(model, tokens) => {
                result?;
                let saved = match tokens {
                    Some(tokens) => self.locale.t(M::AutocompactSaved {
                        model: &model,
                        window: &crate::compactionWindow::label(tokens),
                    }),
                    None => self.locale.t(M::AutocompactCleared { model: &model }),
                };
                self.notice = match crate::compactionWindow::pin() {
                    Some(pin) => format!(
                        "{saved} {}",
                        self.locale.t(M::AutocompactOverridden {
                            window: &crate::compactionWindow::label(pin.tokens),
                            source: &self
                                .locale
                                .t(crate::compactionWindow::pinMessage(&pin.source)),
                        })
                    ),
                    None => saved,
                };
            }
            Request::Settings(session) => {
                let value = result?;
                armillaryProtocol::validate("SessionSettingsView", &value)
                    .map_err(|error| Failure::new("protocol.invalid", error))?;
                if self.session.as_deref() == Some(&session)
                    && matches!(self.dialog, Dialog::Settings)
                {
                    self.settingsView = Some(value);
                }
            }
            Request::SettingsSaved(session) => {
                let value = result?;
                if self.session.as_deref() == Some(&session)
                    && matches!(self.dialog, Dialog::Settings)
                {
                    self.settingsView = Some(value);
                }
                self.notice = self.locale.t(M::SessionSettingsSaved);
            }
            Request::ApprovalMode(session, mode) => {
                validate("SessionApprovalMode", &result?)
                    .map_err(|error| Failure::new("protocol.invalid", error))?;
                if self.session.as_deref() == Some(&session) {
                    self.approvalModeSet(&mode);
                }
            }
            Request::Attached(session, name) => {
                let reference: armillaryProtocol::ArtifactRef = crate::wire::decode(&result?)?;
                self.notice = self.locale.t(M::AttachStaged { name: &name });
                self.attachments.push((session, name, reference));
            }
            Request::Submit(_, _) | Request::Operation => {
                result?;
                self.refreshSnapshot();
            }
        }
        Ok(())
    }
    /// What the interface shows when it opens. A named Session shows in the
    /// pane showing it, else in the focused one. Without one the interface
    /// opens on the lobby: the saved spaces, tabs and splits stay, and the
    /// focused pane lists what asks for attention in place of the Session it
    /// showed, which the Session list reaches.
    pub(super) fn enter(&mut self, session: Option<&str>) {
        if let Some(id) = session {
            self.workbench
                .reveal(crate::workbench::View::Session { session: id.into() });
            self.chooseSession(id.into());
            if crate::approvalMode::launch() {
                self.setApprovalMode(id.into(), armillaryProtocol::ApprovalMode::ApproveAll);
            }
        } else if let Some(shown) = self.viewing().map(str::to_owned) {
            // The Session the interface was left in is the one to return to.
            self.lastSession = Some(shown);
            self.workbench.show(crate::workbench::View::Attention);
        }
    }
    /// Tells herdr the state of the interface where it changed.
    fn tellHerdr(&mut self) -> Result<()> {
        if self.herdr.is_none() {
            return Ok(());
        }
        let standing = super::herdr::standing(self);
        match &mut self.herdr {
            Some(herdr) => herdr.report(&standing),
            None => Ok(()),
        }
    }
    pub async fn run(&mut self, session: Option<&str>) -> Result<Selection> {
        let mut frames = super::frames::Frames::default();
        let mut terminal =
            Terminal::new(CrosstermBackend::new(frames.writer())).map_err(ioError)?;
        let mut events = EventStream::new();
        let mut tick = tokio::time::interval(Duration::from_millis(100));
        self.spawn(Request::Tools, Command::Host(HostCommand::ToolDefinitions));
        if let Some(fault) = self.layoutFault.take() {
            self.report(fault);
        }
        self.listAttention(None);
        self.enter(session);
        if session.is_none() && self.folder.is_some() {
            self.openCreation();
        }
        self.workbenchChanged()?;
        loop {
            if let Err(error) = self.rebuild() {
                self.report(error);
            }
            if let Err(error) = self.saveLayout() {
                self.report(error);
            }
            if let Err(error) = self.tellHerdr() {
                self.report(error);
            }
            terminal.draw(|frame| draw(frame, self)).map_err(ioError)?;
            frames.present()?;
            tokio::select! {
                _=tick.tick()=>{self.tick=self.tick.wrapping_add(1);self.tellUpdate();if self.tick.is_multiple_of(10){self.refreshTasks();self.refreshInputs();self.refreshCrons();self.refreshAgents();self.refreshCandidates();self.refreshStatusLine();}self.workbenchTick();self.refreshTerminal();self.askPerson();}
                event=events.next()=>match event {
                    Some(Ok(event))=>if self.receive(event,&mut events){break},
                    Some(Err(error))=>return Err(ioError(error)),None=>break,
                },
                // Detaching a terminal deliberately cancels its outstanding observation.
                reply=self.jobs.join_next(),if !self.jobs.is_empty()=>{match reply {Some(Ok(reply))=>if let Err(error)=self.reply(reply){self.report(error);},Some(Err(error)) if error.is_cancelled()=>{},Some(Err(error))=>self.report(Failure::new("connection.task",error.to_string())),None=>{}}}
                // The App holds a sender of each channel, so neither ends while it runs.
                Some(update)=self.updates.recv()=>self.observed(update),
                Some(event)=self.attentionEvents.recv()=>self.attentionEvent(event),
            }
        }
        self.layoutChanged = true;
        self.saveLayout()?;
        self.persist()?;
        if let Some(herdr) = &mut self.herdr {
            herdr.release()?;
        }
        // The anonymous Sessions this terminal showed are closed, which deletes them.
        let anonymous: Vec<String> =
            self.followers
                .iter()
                .filter(|(_, follower)| {
                    follower.projection.as_ref().is_some_and(|projection| {
                        projection.snapshot["session"]["anonymous"] == true
                    })
                })
                .map(|(id, _)| id.clone())
                .collect();
        for session in &anonymous {
            self.client
                .request(Command::Session(SessionCommand::Lifecycle {
                    session: session.clone(),
                    action: "close".into(),
                }))
                .await?;
        }
        // Left in the lobby, the Session to return to stays the one selected last.
        Ok(Selection {
            session: self
                .session
                .clone()
                .or_else(|| self.lastSession.clone())
                .filter(|session| !anonymous.contains(session)),
            language: self.locale.language.into(),
        })
    }
}
