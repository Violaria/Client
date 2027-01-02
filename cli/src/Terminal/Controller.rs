mod Actions;
mod Agents;
mod ApprovalMode;
mod Candidates;
mod Crons;
mod DialogueEvents;
mod Events;
mod Export;
mod Fork;
mod Gateway;
mod Inputs;
mod Jump;
pub(crate) use Jump::{JumpEntry, JumpScope};
mod Mcp;
mod Menu;
mod ModelEditor;
mod PermissionRules;
mod Phones;
mod Processes;
mod Projection;
mod Reading;
pub(crate) use Reading::{NeedsAnswers, Readings};
mod Research;
mod SessionCommands;
mod SessionSettings;
mod Setup;
pub(crate) use SessionSettings::{ControlName, SettingsRow, ValueText};
mod Tasks;
mod TerminalJob;
use TerminalJob::TerminalReply;
mod Workbench;
/// How the picker shows a Recipe.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct RecipeFace {
    pub Color: Option<String>,
    pub Description: Option<String>,
}
/// A Recipe of the Host as the jump list and the persona card show it.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct RecipeCard {
    pub Selection: RecipeSelection,
    pub Color: Option<String>,
    pub Description: Option<String>,
    /// The SHA-256 of its avatar.
    pub Avatar: Option<String>,
}
use super::{
    Editor::Editor,
    IoError,
    Keys::{Action, Keys},
    Selection,
    Store::{Draft, DraftStore},
    View::{Document, Draw},
};
use crate::{
    App::{
        Observation::Update,
        Submission::{StateDirectory, Submission},
    },
    Locale,
    Messages::Message as M,
    Ports::{ClientApiCommand, ClientPort, Command, HostCommand, JobCommand, SessionCommand},
    Tools::ToolCatalog,
    Transport::{Failure, Result, ValidateSnapshot},
};
use ArmillaryProtocol::{
    AttentionEvent, AttentionItem, RecipeSelection, SessionCreate, ValidateDocument, VersionRef,
};
pub(crate) use DialogueEvents::Dialogue;
pub(crate) use Projection::SessionProjection;
use crossterm::event::{
    Event, EventStream, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use futures_util::StreamExt;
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
    Phones(uuid::Uuid, bool),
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
    /// The Session list the sidebar reads.
    Listing,
    /// The server's workspaces the sidebar lists.
    Workspaces,
    /// The colours of the Recipes, for the sidebar and the Session list.
    Recipes,
    /// A Recipe's avatar with its digest, decoded unless reading it failed.
    Avatar(String, String, Option<Box<super::Avatar::Picture>>),
    /// The snapshot of a Session the sidebar shows an approval of, with the approval.
    Peek(String, String),
    /// Today's gateway usage.
    Today,
    /// The monthly budgets.
    Budgets,
    /// The Host's readings.
    Health,
    /// The model instances and their status.
    Instances,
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
    /// A fork of the selected Session; the fork is opened when the flag is set.
    Fork(bool),
    /// The controls of a Session's model, for the model choices of `/model`.
    ModelChoices(String),
    /// A Session was archived.
    Archived(String),
    /// A Session was deleted.
    Deleted(String),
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
    ApprovalMode(String, ArmillaryProtocol::ApprovalMode),
    /// A Session's choice about messages from other Sessions was set.
    Messages(String, ArmillaryProtocol::SessionMessageMode),
    Operation,
    Worktrees,
    WorktreeRemoved,
}
struct Reply {
    Request: Request,
    Result: Result<Value>,
}
// Returns the text after the given leading whitespace-separated words of a terminal command.
use ArmillaryClientOrchestration::Slash::Remainder;
pub(crate) enum Dialog {
    Phones(Box<Phones::Panel>),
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
    /// The page in `App::Page`.
    Page,
    /// The settings of the selected Session, one row each; `App::Selected` is the row.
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
    /// Asks before deleting the selected Session.
    Delete,
    /// Choices a command offers; each runs its own command.
    Picker(Box<Picker>),
    /// The worktrees of `App::worktreeWorkspace`.
    Worktrees,
    /// Asks before removing a worktree whose work removal discards.
    WorktreeRemove(Box<ArmillaryProtocol::WorktreeView>),
}
/// Choices a command offers: each row is a label and the command it runs.
pub(crate) struct Picker {
    pub Title: String,
    pub Rows: Vec<(String, String)>,
    pub Index: usize,
}
/// Text a command opened.
pub(crate) struct Page {
    pub Title: String,
    pub Text: crate::Present::Text,
    /// The tick its telling began at; none shows the whole text at once.
    pub Told: Option<u64>,
}
/// What the Session list shows of one `SessionView`.
pub(crate) struct SessionRow {
    pub Id: String,
    /// The `SessionView`, as the Session list shows it.
    pub View: Value,
}
/// The output of the open Job as read so far.
#[derive(Default)]
pub(crate) struct JobOutput {
    pub Entries: Vec<ArmillaryProtocol::JobOutputChunk>,
    /// The sequence of the last chunk read; the next page is read after it.
    pub Cursor: u64,
    pub Complete: bool,
    pub Truncated: bool,
}
pub(crate) struct App {
    pub TerminalJob: Option<TerminalJob::Panel>,
    TerminalEpoch: u64,
    Client: ClientPort,
    pub Locale: Locale,
    pub Host: String,
    Scope: String,
    Directory: PathBuf,
    pub Keys: Keys,
    pub Editor: Editor,
    Store: DraftStore,
    Draft: Draft,
    HistoryIndex: Option<usize>,
    HistorySaved: String,
    pub Session: Option<String>,
    /// Files imported for the next message, by Session, with their file names.
    Attachments: Vec<(String, String, ArmillaryProtocol::ArtifactRef)>,
    /// Each Session a pane shows, with the selected one.
    Followers: BTreeMap<String, Workbench::Follower>,
    Generation: u64,
    SelectionEpoch: u64,
    Selecting: bool,
    Updates: mpsc::Receiver<Workbench::Observed>,
    UpdateSender: mpsc::Sender<Workbench::Observed>,
    pub Workbench: crate::Workbench::Workbench,
    LayoutPath: PathBuf,
    _LayoutLease: std::fs::File,
    LayoutChanged: bool,
    /// The fault that made the saved layout unusable, shown once at start.
    LayoutFault: Option<Failure>,
    /// The workbench prefix was pressed; the next key is the workbench's.
    Prefix: bool,
    /// The area the panes of the selected tab take, as last drawn.
    pub PaneArea: Rect,
    /// The attention items, most urgent first.
    pub Attention: Vec<AttentionItem>,
    /// What the Sessions of the attention list are about, as far as known.
    pub Titles: BTreeMap<String, String>,
    TitlesAsked: std::collections::BTreeSet<String>,
    AttentionCursor: Option<u64>,
    AttentionStream: Option<Workbench::AbortOnDrop>,
    AttentionRetry: Option<Instant>,
    AttentionEvents: mpsc::Receiver<Result<Option<AttentionEvent>>>,
    AttentionSender: mpsc::Sender<Result<Option<AttentionEvent>>>,
    pub Notices: crate::Workbench::Notification::Notices,
    /// The selected sidebar row while the sidebar holds the selection: the
    /// workspaces' rows first, then the Sessions'.
    pub Sidebar: Option<usize>,
    /// The server's workspaces, as last read.
    pub ServerWorkspaces: Vec<String>,
    /// The colour each Recipe is shown in, as last read.
    pub RecipeColours: std::collections::BTreeMap<String, [u8; 3]>,
    /// The Host's Recipes, as last read.
    pub RecipeCards: Vec<RecipeCard>,
    /// Each Recipe's avatar by its digest; none while it is read or when it could not be.
    pub Avatars: BTreeMap<String, (String, Option<std::rc::Rc<super::Avatar::Picture>>)>,
    /// The pending approval the sidebar shows, with its Session.
    pub Peeked: Option<(String, Value)>,
    /// The approval whose Session was last read for the sidebar.
    PeekAsked: Option<String>,
    /// What the overview and the status line show of the Host.
    pub Readings: Readings,
    /// The lines the Host overview of the focused pane is scrolled down by.
    pub OverviewScroll: usize,
    /// The Sessions the sidebar knows, as last read; apart from the rows of the
    /// Session list, so a refresh never moves its selection.
    pub Listing: Vec<Value>,
    ListingDue: Option<Instant>,
    ListingBusy: bool,
    ListingFailed: bool,
    /// The sidebar's rows as last drawn, each with its index, for the mouse.
    pub SidebarHits: Vec<(Rect, usize)>,
    /// The sidebar as last drawn; a drag of its right column sets its width.
    pub SidebarArea: Option<Rect>,
    Dragging: bool,
    /// What the jump list shows.
    pub JumpScope: JumpScope,
    /// The words the Session list is narrowed to.
    pub SessionQuery: String,
    pub Page: Option<Page>,
    pub UsageView: Option<Value>,
    UsageBusy: bool,
    pub Sessions: Vec<SessionRow>,
    pub Worktrees: Vec<ArmillaryProtocol::WorktreeView>,
    /// The workspace whose worktrees the list shows.
    pub WorktreeWorkspace: Option<String>,
    pub Selected: usize,
    MenuParent: Option<Box<Dialog>>,
    FromMenu: bool,
    pub MenuQuery: String,
    pub MenuSelection: Option<usize>,
    pub HideSuggestions: bool,
    /// When Escape was last pressed outside a dialog.
    EscapedAt: Option<Instant>,
    pub CreationRecipes: Vec<RecipeSelection>,
    pub CreationFaces: Vec<RecipeFace>,
    pub CreationWorkspaces: Vec<String>,
    pub DraftObjects: Vec<VersionRef>,
    pub DraftKind: Option<usize>,
    DraftEpoch: u64,
    CreationEpoch: u64,
    /// Whether the creation dialog was opened from the jump list, which Esc returns to.
    CreationFromJump: bool,
    Creating: bool,
    pub Capabilities: Option<Value>,
    /// The `SessionSettingsView` the settings dialog read.
    pub SettingsView: Option<Value>,
    pub CronView: Option<Value>,
    pub AgentView: Option<Value>,
    pub CandidateView: Option<Value>,
    CandidateQuery: Option<crate::Ports::CandidateCommand>,
    CandidateEpoch: u64,
    pub GatewayView: Option<Value>,
    pub ModelEditorView: Option<Value>,
    ModelEditorBusy: bool,
    pub McpView: Option<Value>,
    pub HooksView: Option<Value>,
    pub PermissionRulesView: Option<Value>,
    pub ResearchView: Option<crate::Research::View>,
    ResearchBusy: bool,
    /// Empty until the Host has answered with its tool definitions.
    pub(super) Tools: ToolCatalog,
    McpBusy: bool,
    GatewayBusy: bool,
    pub(super) GatewaySecret: Gateway::SecretInput,
    AgentQuery: Option<crate::Ports::AgentCommand>,
    CronHistory: bool,
    pub InputSelected: usize,
    pub TaskList: Vec<Value>,
    pub TaskDetail: Option<Value>,
    pub TaskOutput: JobOutput,
    pub Activity: Option<Value>,
    pub ActivityPath: Option<String>,
    ActivityAfter: u64,
    pub TaskSelected: usize,
    TaskId: Option<String>,
    TaskEpoch: u64,
    TaskBefore: Option<u64>,
    TaskNext: Option<u64>,
    pub Dialog: Dialog,
    pub DialogScroll: usize,
    /// The question shown last without being asked for.
    Asked: Option<String>,
    pub Scroll: usize,
    /// Whether conversations show reasoning and the details of tool work.
    pub Details: bool,
    /// A submission is recorded that the Host has not confirmed.
    pub Pending: bool,
    /// That submission is on its way, so its outcome is still to come.
    pub Submitting: bool,
    pub Notice: String,
    pub Tick: u64,
    /// The sky clock: where it is observed from, the colour depth it is drawn in, the clock it reads,
    /// and its pictures of the current moment.
    pub Location: crate::Sky::Location,
    pub Depth: crate::Present::Depth,
    pub(super) Theme: super::Theme::Theme,
    pub(super) Preferences: super::Preferences::Preferences,
    /// The Vim keys of the message input, when they are on.
    pub(super) Vim: Option<super::Vim::Vim>,
    pub(super) StatusLine: super::Preferences::StatusLine,
    pub Clock: fn() -> crate::Sky::Ephemeris::Moment,
    pub Sky: super::SkyClock::Kept,
    /// The seed of the lots that cast the stage in front of the sky clock;
    /// none shows the sky alone.
    pub StageSeed: Option<u64>,
    /// The elements kept off the stage.
    pub StageWithout: Vec<crate::Sky::StageRendering::Element>,
    pub StageLimits: crate::Sky::StageRendering::Limits,
    /// The Session selected last on this Host before the interface opened,
    /// which `/session select .` returns to from the lobby.
    pub LastSession: Option<String>,
    /// The address of the Host's web console, which links to pictures begin with.
    pub Web: Option<String>,
    /// The folder of this device the interface was started in.
    pub Folder: Option<ArmillaryProtocol::Folder>,
    pub(super) Connection: Option<tokio::sync::watch::Receiver<bool>>,
    /// The message that waits for the Session being created for it.
    FirstMessage: Option<String>,
    CreatedSession: Option<String>,
    /// The automatic updates of this client.
    pub(super) Update: Option<crate::App::Updates>,
    /// Reports the state of the interface to herdr inside one of its panes.
    pub(super) Herdr: Option<super::Herdr::Reporter>,
    /// The terminal window title last written.
    TitleShown: Option<String>,
    Jobs: JoinSet<Reply>,
    PasteUntil: Option<Instant>,
    pub InputWidth: usize,
}
use ArmillaryClientCore::SessionProjection::IsTerminalRun as Terminal;
impl App {
    pub fn New(
        Client: ClientPort,
        Language: &str,
        Scope: &str,
        Host: &str,
        Keys: Keys,
        InitialSession: Option<&str>,
    ) -> Result<Self> {
        let Directory = crate::App::State::StateHome()?.join("terminal");
        Self::NewIn(
            Client,
            Language,
            Scope,
            Host,
            Keys,
            Directory,
            InitialSession,
        )
    }
    pub(crate) fn NewIn(
        Client: ClientPort,
        Language: &str,
        Scope: &str,
        Host: &str,
        Keys: Keys,
        Directory: PathBuf,
        InitialSession: Option<&str>,
    ) -> Result<Self> {
        let Theme = super::Theme::Theme::Load(&Directory);
        let Preferences = super::Preferences::Preferences::Load(&Directory);
        let PreferencesFault = Preferences.as_ref().err().cloned();
        let Preferences = match Preferences {
            Ok(Explicit) => Explicit,
            // The fault is displayed on startup. Keep the recovery UI usable.
            Err(_) => Default::default(),
        };
        let (Store, Draft) = match InitialSession {
            Some(Id) => DraftStore::Open(&Directory, Scope, Id)?,
            None => DraftStore::Lobby(&Directory, Scope)?,
        };
        let Editor = Editor::New(Draft.Text.clone());
        let (LayoutPath, LayoutLease) = Self::WindowLayout(&Directory, Scope)?;
        let (Workbench, LayoutFault) = Self::OpenWorkbench(&LayoutPath);
        let (UpdateSender, Updates) = mpsc::channel(256);
        let (AttentionSender, AttentionEvents) = mpsc::channel(64);
        Ok(Self {
            TerminalJob: None,
            TerminalEpoch: 0,
            Client,
            Locale: Locale::New(Language),
            Host: Host.into(),
            Scope: Scope.into(),
            Directory,
            Keys,
            Editor,
            Store,
            Draft,
            HistoryIndex: None,
            HistorySaved: String::new(),
            Session: InitialSession.map(String::from),
            Followers: BTreeMap::new(),
            Generation: 0,
            SelectionEpoch: 0,
            Selecting: false,
            Updates,
            UpdateSender,
            Workbench,
            LayoutPath,
            _LayoutLease: LayoutLease,
            LayoutChanged: false,
            LayoutFault: LayoutFault
                .or_else(|| Theme.as_ref().err().cloned())
                .or(PreferencesFault),
            Prefix: false,
            PaneArea: Rect::default(),
            Attention: Vec::new(),
            Titles: BTreeMap::new(),
            TitlesAsked: std::collections::BTreeSet::new(),
            AttentionCursor: None,
            AttentionStream: None,
            AttentionRetry: None,
            AttentionEvents,
            AttentionSender,
            Notices: Default::default(),
            Sidebar: None,
            ServerWorkspaces: Vec::new(),
            RecipeColours: std::collections::BTreeMap::new(),
            RecipeCards: Vec::new(),
            Avatars: BTreeMap::new(),
            Peeked: None,
            PeekAsked: None,
            Readings: Readings::default(),
            OverviewScroll: 0,
            Listing: Vec::new(),
            ListingDue: None,
            ListingBusy: false,
            ListingFailed: false,
            SidebarHits: Vec::new(),
            SidebarArea: None,
            Dragging: false,
            JumpScope: JumpScope::All,
            SessionQuery: String::new(),
            Page: None,
            UsageView: None,
            UsageBusy: false,
            Sessions: Vec::new(),
            Worktrees: Vec::new(),
            WorktreeWorkspace: None,
            Selected: 0,
            MenuParent: None,
            FromMenu: false,
            MenuQuery: String::new(),
            MenuSelection: None,
            HideSuggestions: false,
            EscapedAt: None,
            CreationRecipes: Vec::new(),
            CreationFaces: Vec::new(),
            CreationWorkspaces: Vec::new(),
            DraftObjects: Vec::new(),
            DraftKind: None,
            DraftEpoch: 0,
            CreationEpoch: 0,
            CreationFromJump: false,
            Creating: false,
            Capabilities: None,
            SettingsView: None,
            CronView: None,
            AgentView: None,
            CandidateView: None,
            CandidateQuery: None,
            CandidateEpoch: 0,
            GatewayView: None,
            ModelEditorView: None,
            ModelEditorBusy: false,
            McpView: None,
            HooksView: None,
            PermissionRulesView: None,
            ResearchView: None,
            ResearchBusy: false,
            Tools: ToolCatalog::default(),
            McpBusy: false,
            GatewayBusy: false,
            GatewaySecret: Gateway::SecretInput::default(),
            AgentQuery: None,
            CronHistory: false,
            InputSelected: 0,
            TaskList: vec![],
            TaskDetail: None,
            TaskOutput: JobOutput::default(),
            Activity: None,
            ActivityPath: None,
            ActivityAfter: 0,
            TaskSelected: 0,
            TaskId: None,
            TaskEpoch: 0,
            TaskBefore: None,
            TaskNext: None,
            Dialog: Dialog::None,
            DialogScroll: 0,
            Asked: None,
            Scroll: 0,
            Details: false,
            Pending: false,
            Submitting: false,
            Notice: String::new(),
            Attachments: Vec::new(),
            Tick: 0,
            Location: crate::Sky::Geneva,
            Theme: match Theme {
                Ok(Explicit) => Explicit,
                // The load error is shown above. Use terminal colours for recovery.
                Err(_) => super::Theme::Theme::Terminal,
            },
            Vim: Preferences.Vim.then(super::Vim::Vim::default),
            Depth: Preferences.Depth(),
            Preferences,
            StatusLine: super::Preferences::StatusLine::default(),
            Clock: super::SkyClock::SystemClock,
            Sky: super::SkyClock::Kept::default(),
            StageSeed: None,
            StageWithout: Vec::new(),
            StageLimits: crate::Sky::StageRendering::Limits::default(),
            Web: None,
            Folder: None,
            Connection: None,
            FirstMessage: None,
            CreatedSession: None,
            Update: None,
            LastSession: None,
            Herdr: None,
            TitleShown: None,
            Jobs: JoinSet::new(),
            PasteUntil: None,
            InputWidth: 80,
        })
    }
    /// The text a fault is shown with: its message and its code.
    pub(crate) fn FaultText(&self, Error: &Failure) -> String {
        format!("{} [{}]", self.Locale.Error(Error, &self.Host), Error.Code)
    }
    /// Whether the folder a Session works in is out of reach.
    pub(crate) fn FolderOffline(&self, Session: &Value) -> bool {
        let Some(Place) = Session.get("Folder") else {
            return false;
        };
        let Here = self
            .Folder
            .as_ref()
            .is_some_and(|Folder| Place["Folder"]["DeviceId"] == Folder.DeviceId);
        match &self.Connection {
            Some(Connection) if Here => !*Connection.borrow(),
            _ => Place["Online"] != true,
        }
    }
    /// Says that this client was updated, or why it was not.
    fn TellUpdate(&mut self) {
        match self.Update.as_mut().and_then(crate::App::Updates::News) {
            Some(Ok(Release)) => {
                self.Notice = self.Locale.T(M::UpdateInstalled { Release: &Release });
            }
            Some(Err(Error)) => self.Report(Error),
            None => {}
        }
    }
    fn Report(&mut self, Error: Failure) {
        self.Notice = self.FaultText(&Error);
        if matches!(self.Dialog, Dialog::Terminal)
            && let Some(Panel) = &mut self.TerminalJob
        {
            Panel.Fault = self.Notice.clone();
        }
    }
    fn Spawn(&mut self, Request: Request, Command: Command) {
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            Reply {
                Request,
                Result: Client.Request(Command).await,
            }
        });
    }
    fn Persist(&mut self) -> Result<()> {
        let mut Next = self.Draft.clone();
        if self.Session.is_none() && Next.Text != self.Editor.Buffer.Text {
            Next.Transfer = None;
        }
        Next.Text = self.Editor.Buffer.Text.clone();
        self.Store.Save(&Next)?;
        self.Draft = Next;
        Ok(())
    }
    pub fn Busy(&self) -> bool {
        !self.Jobs.is_empty()
    }
    fn Conversation(&self) -> Result<&ArmillaryClientOrchestration::Conversation> {
        self.Session
            .as_deref()
            .and_then(|Id| self.Projection(Id))
            .map(|Projection| &Projection.State)
            .ok_or_else(|| Failure::New("Argument.Session", "Select a session"))
    }
    pub fn ActiveRun(&self) -> Option<&Value> {
        let Conversation = self.Conversation().ok()?;
        let Run = Conversation.Model().ActiveRun()?;
        Conversation.Snapshot()["Runs"]
            .as_array()?
            .iter()
            .find(|Item| Item["Id"] == Run.Id)
    }
    fn PendingApproval(&self) -> Option<ArmillaryProtocol::ApprovalView> {
        self.Conversation().ok()?.Model().Pending().next().cloned()
    }
    /// The Run whose calls of unknown outcome keep the Session waiting.
    pub(crate) fn UnresolvedRun(&self) -> Option<&Value> {
        self.Snapshot()?
            .get("Runs")?
            .as_array()?
            .iter()
            .find(|Run| Run["State"] == "ReconcileRequired")
    }
    /// Reads the Session again, to show what its events leave out.
    fn RefreshSnapshot(&mut self) {
        if let Some(Id) = self.Session.clone() {
            self.Spawn(
                Request::Snapshot(Id.clone()),
                Command::Session(SessionCommand::Snapshot(Id)),
            );
        }
    }
    fn Reply(&mut self, Reply: Reply) -> Result<()> {
        let Result = Reply.Result;
        self.ClearBusy(&Reply.Request);
        if let Request::Input(InputRequest::Withdrawn(Session, Id)) = &Reply.Request
            && self.Session.as_deref() == Some(Session)
            && Result.as_ref().is_err_and(|Error| {
                matches!(
                    Error.Code.as_str(),
                    "Input.ConsumedConflict" | "Input.NotFound" | "Input.NotEditable"
                )
            })
        {
            let mut Draft = self.Draft.clone();
            Draft.InputWithdrawals.retain(|Pending| Pending != Id);
            self.Store.Save(&Draft)?;
            self.Draft = Draft;
        }
        if let Request::Input(InputRequest::Sent(Session, _))
        | Request::CronCreated(Session, _)
        | Request::AgentChanged(Session, _) = &Reply.Request
            && self.Session.as_deref() == Some(Session)
        {
            self.Pending = self.SessionPending(Session)?;
        }
        if let Request::Submit(Owner, Original) = &Reply.Request {
            if self.Session.as_ref() != Some(Owner) {
                Result?;
                return Ok(());
            }
            if let Some(Session) = &self.Session {
                self.Pending = self.SessionPending(Session)?;
            }
            if Result.is_ok() && self.Editor.Buffer.Text == *Original {
                self.Editor.Replace(String::new());
                self.Persist()?;
            }
        }
        self.ApplyReply(Reply.Request, Result)
    }

    fn ForkReply(&mut self, Open: bool, Reply: Value) -> Result<()> {
        let Id = crate::Wire::Text(&Reply, "Session")?;
        self.Notice = match Reply.get("PromptError").and_then(Value::as_str) {
            Some(Code) => self.Locale.T(M::ForkPromptError { Id, Code }),
            None if Open => {
                self.ChooseSession(Id.to_owned());
                String::new()
            }
            None => self.Locale.T(M::ForkCreated { Id }),
        };
        Ok(())
    }

    fn ApplyReply(&mut self, Request: Request, Result: Result<Value>) -> Result<()> {
        match Request {
            Request::Phones(Id, List) => {
                if let Dialog::Phones(Panel) = &mut self.Dialog {
                    Panel.Reply(Id, List, Result)?;
                }
            }
            Request::Terminal(Request) => self.TerminalReply(Request, Result)?,
            Request::Candidate(Request) => self.CandidateReply(Request, Result)?,
            Request::Research(Session) => self.ResearchReply(Session, Result?)?,
            Request::Mcp => {
                let Value = Result?;
                crate::Mcp::Validate(&Value)?;
                self.McpView = Some(Value);
                self.Notice = self.Locale.T(M::McpTitle);
            }
            Request::PermissionRules => {
                self.PermissionRulesView = Some(Result?);
                self.Notice = self.Locale.T(M::PermissionRuleTitle);
            }
            Request::PermissionRuleRemoved => {
                Result?;
                self.OpenPermissionRules();
            }
            Request::Hooks => {
                self.HooksView = Some(Result?);
                self.Notice = self.Locale.T(M::HookTitle);
            }
            Request::ModelEditor => {
                let Value = Result?;
                self.ModelEditorView = Some(Value);
                self.Notice = self.Locale.T(M::RecipeEditorTitle);
            }
            Request::Gateway | Request::GatewaySecret => {
                let Value = Result?;
                self.GatewayView = Some(Value);
                self.Notice = self.Locale.T(M::GatewayTitle);
            }
            Request @ (Request::Agents(_) | Request::AgentChanged(_, _)) => {
                self.AgentReply(Request, Result?)?
            }
            Request @ (Request::Crons(_) | Request::CronCreated(_, _)) => {
                self.CronReply(Request, Result?)?
            }
            Request::Input(Request) => self.InputReply(Request, Result?)?,
            Request::Capabilities(Session) => {
                let Value = Result?;
                if self.Session.as_deref() == Some(&Session)
                    && matches!(self.Dialog, Dialog::Capabilities)
                {
                    crate::Composition::Validate(&Value, &Session)?;
                    self.Capabilities = Some(Value);
                }
            }
            Request @ (Request::Tasks(_, _)
            | Request::Job(_, _, _)
            | Request::JobChanged(_, _)
            | Request::Activity(_, _, _, _, _)) => self.TaskReply(Request, Result?)?,
            Request::Sessions => self.SessionsReply(&Result?)?,
            Request::Listing => self.Listed(Result),
            Request::Workspaces => self.WorkspacesListed(Result),
            Request::Recipes => self.RecipesListed(Result),
            Request::Avatar(Recipe, Digest, Picture) => {
                self.AvatarRead(Recipe, Digest, Picture, Result)
            }
            Request::Peek(Session, Approval) => self.PeekRead(&Session, &Approval, Result),
            Request
            @ (Request::Today | Request::Budgets | Request::Health | Request::Instances) => {
                self.ReadingReply(Request, Result)
            }
            Request::Selected(Epoch, Id) if Epoch == self.SelectionEpoch => {
                self.SelectedReply(&Id, Result)?
            }
            Request::Selected(_, _) => {}
            Request::Snapshot(Id) if self.Session.as_ref() != Some(&Id) => {}
            Request::Snapshot(Id) | Request::Follow(Id, _)
                if Result
                    .as_ref()
                    .is_err_and(|Error| Error.Code == "Session.NotFound") =>
            {
                self.Vanished(&Id)?
            }
            Request::Snapshot(Id) => {
                // A refresh updates the conversation in place, including a background pane.
                self.Admit(Result?, &Id)?;
                self.Notice.clear();
            }
            Request::Follow(Id, Generation) => self.Followed(&Id, Generation, Result?)?,
            Request::Attention(After) => {
                let Listed = Result.and_then(|Value| self.AttentionListed(After, Value));
                if let Err(Error) = Listed {
                    // The list is read again after a pause, as when its stream ends.
                    self.AttentionRetry = Some(Instant::now() + Duration::from_secs(10));
                    return Err(Error);
                }
            }
            // A title is optional: without one the list shows the Session's Recipe.
            Request::Title(Session) => {
                if let Some(Title) = Result.ok().as_ref().and_then(Workbench::TitleOf) {
                    // A name the person gave stands before it.
                    self.Titles.entry(Session).or_insert(Title);
                }
            }
            Request::Seen => {
                Result?;
            }
            Request::Desk(Line) => self.DeskReply(&Line, &Result?)?,
            Request::Statistics(Year) => self.StatisticsReply(Year, Result?)?,
            Request::Usage => self.UsageView = Some(Result?),
            Request::Tools => {
                self.Tools = ToolCatalog::Parse(&Result?)?;
                self.Invalidate();
            }
            Request::DraftObjects(Epoch) => {
                if Epoch == self.DraftEpoch && matches!(self.Dialog, Dialog::DraftObjects) {
                    self.DraftObjects = crate::Wire::Decode(&Result?)?;
                }
            }
            Request::CreationCatalog(Epoch) => {
                if Epoch == self.CreationEpoch
                    && matches!(self.Dialog, Dialog::NewRecipe | Dialog::NewWorkspace(_))
                {
                    let (Recipes, Workspaces): (Vec<(RecipeSelection, RecipeFace)>, _) =
                        crate::Wire::Decode(&Result?)?;
                    (self.CreationRecipes, self.CreationFaces) = Recipes.into_iter().unzip();
                    self.CreationWorkspaces = Workspaces;
                }
            }
            Request::Labelled => self.LabelledReply(&Result?)?,
            Request::Fork(Open) => self.ForkReply(Open, Result?)?,
            Request::ModelChoices(Session) => self.ModelChoices(&Session, Result?)?,
            Request::Archived(Session) => {
                Result?;
                self.Notice = self.Locale.T(M::SessionArchived {
                    Id: crate::Present::ShortId(&Session),
                });
                self.RefreshSnapshot();
            }
            Request::Deleted(Session) => {
                Result?;
                self.Deleted(&Session)?;
            }
            Request::Create => {
                self.Creating = false;
                let Value = Result?;
                ValidateDocument("SessionView", &Value)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                let Id = crate::Wire::Text(&Value, "Id")?.to_string();
                self.CreatedSession = Some(Id.clone());
                self.ChooseSession(Id);
            }
            Request::Worktrees => {
                let List: ArmillaryProtocol::WorktreeList = crate::Wire::Decode(&Result?)?;
                self.Worktrees = List.Items;
                self.Selected = self.Selected.min(self.Worktrees.len().saturating_sub(1));
            }
            Request::WorktreeRemoved => {
                Result?;
                self.ListWorktrees();
            }
            Request::CompactionWindow(Model, Tokens) => {
                Result?;
                self.CompactionWindowSaved(&Model, Tokens);
            }
            Request::Settings(Session) => self.SettingsReply(&Session, Result?)?,
            Request::SettingsSaved(Session) => self.SettingsSavedReply(&Session, Result?),
            Request::ApprovalMode(Session, Mode) => {
                ValidateDocument("SessionApprovalMode", &Result?)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                if self.Session.as_deref() == Some(&Session) {
                    self.ApprovalModeSet(&Mode);
                }
            }
            Request::Messages(Session, Mode) => {
                ValidateDocument("SessionView", &Result?)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                if self.Session.as_deref() == Some(&Session) {
                    self.MessagesSet(&Mode);
                    self.RefreshSnapshot();
                }
            }
            Request::Attached(Session, Name) => {
                let Reference: ArmillaryProtocol::ArtifactRef = crate::Wire::Decode(&Result?)?;
                self.Notice = self.Locale.T(M::AttachStaged { Name: &Name });
                self.Attachments.push((Session, Name, Reference));
            }
            Request::Submit(_, _) | Request::Operation => {
                Result?;
                self.RefreshSnapshot();
            }
        }
        Ok(())
    }
    /// Clears the busy flag of the panel that sent the request.
    fn ClearBusy(&mut self, Request: &Request) {
        if matches!(
            Request,
            Request::Submit(..)
                | Request::Input(InputRequest::Sent(..))
                | Request::CronCreated(..)
                | Request::AgentChanged(..)
                | Request::Candidate(CandidateRequest::Changed(..))
        ) {
            self.Submitting = false;
        }
        if matches!(Request, Request::ModelEditor) {
            self.ModelEditorBusy = false;
        }
        if matches!(Request, Request::Research(_)) {
            self.ResearchBusy = false;
        }
        if matches!(Request, Request::Mcp) {
            self.McpBusy = false;
        }
        if matches!(Request, Request::Usage) {
            self.UsageBusy = false;
        }
        if matches!(Request, Request::Gateway | Request::GatewaySecret) {
            self.GatewayBusy = false;
        }
    }
    /// Whether the Session still has something waiting to be sent.
    fn SessionPending(&self, Session: &str) -> Result<bool> {
        Ok(self.CandidatePending(Session)?
            || self.AgentPending(Session)?
            || self.CronPending(Session)?
            || self.InputPending(Session)?
            || Submission::Open(&StateDirectory()?, &self.Scope, Session)?
                .Pending()?
                .is_some())
    }
    /// Shows a Session's research view while the research dialog is open.
    fn ResearchReply(&mut self, Session: Option<String>, Value: Value) -> Result<()> {
        if self.Session == Session && matches!(self.Dialog, Dialog::Research) {
            let View: crate::Research::View = serde_json::from_value(Value)
                .map_err(|Error| Failure::New("Protocol.Invalid", Error.to_string()))?;
            self.ResearchView = Some(View);
            self.Notice = self.Locale.T(M::ResearchTitle);
        }
        Ok(())
    }
    /// Replaces the Session list and records the names it carries.
    fn SessionsReply(&mut self, Value: &Value) -> Result<()> {
        let Sessions = Value
            .as_array()
            .ok_or_else(|| Failure::New("Protocol.Invalid", "Invalid session list"))?;
        let mut Rows = Vec::new();
        for Session in Sessions {
            if let (Some(Id), Some(Name)) = (Session["Id"].as_str(), Session["Name"].as_str()) {
                self.Titles.insert(Id.into(), Name.into());
            }
            ValidateDocument("SessionView", Session)
                .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
            Rows.push(SessionRow {
                Id: crate::Wire::Text(Session, "Id")?.into(),
                View: Session.clone(),
            });
        }
        if let Some(Folder) = &self.Folder {
            // The Sessions of this folder stand first.
            Rows.sort_by_key(|Row| Row.View["WorkspaceId"] != Folder.Id);
        }
        self.Sessions = Rows;
        self.Selected = self.Selected.min(self.Sessions.len().saturating_sub(1));
        Ok(())
    }
    /// Shows the selected Session and sends the first message of one just created.
    fn SelectedReply(&mut self, Id: &str, Result: Result<Value>) -> Result<()> {
        self.Selecting = false;
        let Value = Result?;
        ValidateSnapshot(&Value, Id)?;
        self.SetSnapshot(Value)?;
        self.Notice.clear();
        if self.CreatedSession.take().as_deref() == Some(Id)
            && let Some(Message) = self.FirstMessage.take()
        {
            self.Editor.Replace(Message);
            self.Submit(false)?;
        }
        Ok(())
    }
    /// Records a Session's new name and labels and shows them.
    fn LabelledReply(&mut self, View: &Value) -> Result<()> {
        let Id = crate::Wire::Text(View, "Id")?;
        match View["Name"].as_str() {
            Some(Name) => {
                self.Titles.insert(Id.into(), Name.into());
            }
            None => {
                self.Titles.remove(Id);
            }
        }
        let Directory = View["Worktree"]["Name"]
            .as_str()
            .map_or_else(|| View["WorkspaceId"].as_str(), Some);
        let Tags: Vec<_> = View["Tags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|Tag| format!("#{Tag}"))
            .collect();
        let Named = self.Titles.get(Id).map(String::as_str);
        self.Notice = Named
            .into_iter()
            .chain(Tags.iter().map(String::as_str))
            .chain(Directory)
            .collect::<Vec<_>>()
            .join(" · ");
        self.RefreshSnapshot();
        Ok(())
    }
    /// Reports a saved or cleared compaction window and any pin over it.
    fn CompactionWindowSaved(&mut self, Model: &str, Tokens: Option<u64>) {
        let Saved = match Tokens {
            Some(Tokens) => self.Locale.T(M::AutocompactSaved {
                Model,
                Window: &crate::CompactionWindow::Label(Tokens),
            }),
            None => self.Locale.T(M::AutocompactCleared { Model }),
        };
        self.Notice = match crate::CompactionWindow::Pin() {
            Some(Pin) => format!(
                "{Saved} {}",
                self.Locale.T(M::AutocompactOverridden {
                    Window: &crate::CompactionWindow::Label(Pin.Tokens),
                    Source: &self
                        .Locale
                        .T(crate::CompactionWindow::PinMessage(&Pin.Source)),
                })
            ),
            None => Saved,
        };
    }
    /// Shows a Session's settings while the settings dialog is open.
    fn SettingsReply(&mut self, Session: &str, Value: Value) -> Result<()> {
        ArmillaryProtocol::ValidateDocument("SessionSettingsView", &Value)
            .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
        if self.Session.as_deref() == Some(Session) && matches!(self.Dialog, Dialog::Settings) {
            self.SettingsView = Some(Value);
        }
        Ok(())
    }
    /// Shows a Session's saved settings and reports the save.
    fn SettingsSavedReply(&mut self, Session: &str, Value: Value) {
        if self.Session.as_deref() == Some(Session) && matches!(self.Dialog, Dialog::Settings) {
            self.SettingsView = Some(Value);
        }
        self.Notice = self.Locale.T(M::SessionSettingsSaved);
    }
    /// What the interface shows when it opens. A named Session shows in the
    /// pane showing it, else in the focused one. Without one the interface
    /// opens on the lobby: the saved spaces, tabs and splits stay, and the
    /// focused pane lists what asks for attention in place of the Session it
    /// showed, which the Session list reaches.
    pub(super) fn Enter(&mut self, Session: Option<&str>) {
        if let Some(Id) = Session {
            self.Workbench
                .Reveal(crate::Workbench::View::Session { Session: Id.into() });
            self.ChooseSession(Id.into());
            if let Some(Mode) = crate::ApprovalMode::Launch() {
                self.SetApprovalMode(Id.into(), Mode);
            }
        } else if let Some(Shown) = self.Viewing().map(str::to_owned) {
            // The Session the interface was left in is the one to return to.
            self.LastSession = Some(Shown);
            self.Workbench.Show(crate::Workbench::View::Lobby);
        }
    }
    /// Writes the terminal window title where it changed.
    fn ShowTitle(&mut self) -> Result<()> {
        let Title = self.WindowTitle();
        if Title == self.TitleShown {
            return Ok(());
        }
        match Title.as_deref() {
            Some(Title) => WriteTitle(Title)?,
            // An empty title clears the one written before.
            None => WriteTitle("")?,
        }
        self.TitleShown = Title;
        Ok(())
    }
    /// Tells herdr the state of the interface where it changed.
    fn TellHerdr(&mut self) -> Result<()> {
        if self.Herdr.is_none() {
            return Ok(());
        }
        let Standing = super::Herdr::Standing(self);
        match &mut self.Herdr {
            Some(Herdr) => Herdr.Report(&Standing),
            None => Ok(()),
        }
    }
    pub async fn Run(&mut self, Session: Option<&str>) -> Result<Selection> {
        let mut Frames = super::Frames::Frames::default();
        let mut Terminal =
            Terminal::new(CrosstermBackend::new(Frames.Writer())).map_err(IoError)?;
        let mut Events = EventStream::new();
        let mut Tick = tokio::time::interval(Duration::from_millis(100));
        self.Spawn(Request::Tools, Command::Host(HostCommand::ToolDefinitions));
        if let Some(Fault) = self.LayoutFault.take() {
            self.Report(Fault);
        }
        self.ListAttention(None);
        self.ListWorkspaces();
        self.ListRecipes();
        self.ListSessions();
        // The interface opens on the lobby and its sky; a Session is created when asked for.
        self.Enter(Session);
        self.WorkbenchChanged()?;
        loop {
            if let Err(Error) = self.Rebuild() {
                self.Report(Error);
            }
            if let Err(Error) = self.SaveLayout() {
                self.Report(Error);
            }
            if let Err(Error) = self.TellHerdr() {
                self.Report(Error);
            }
            Terminal.draw(|Frame| Draw(Frame, self)).map_err(IoError)?;
            Frames.Present()?;
            self.ShowTitle()?;
            tokio::select! {
                _=Tick.tick()=>{self.Tick=self.Tick.wrapping_add(1);self.TellUpdate();if self.Tick.is_multiple_of(10){self.RefreshTasks();self.RefreshInputs();self.RefreshCrons();self.RefreshAgents();self.RefreshCandidates();self.RefreshStatusLine();}self.WorkbenchTick();self.ReadingsTick();self.PeekTick();self.RefreshTerminal();self.AskPerson();}
                Event=Events.next()=>match Event {
                    Some(Ok(Event))=>if self.Receive(Event,&mut Events){break},
                    Some(Err(Error))=>return Err(IoError(Error)),None=>break,
                },
                // Detaching a terminal deliberately cancels its outstanding observation.
                Reply=self.Jobs.join_next(),if !self.Jobs.is_empty()=>{match Reply {Some(Ok(Reply))=>if let Err(Error)=self.Reply(Reply){self.Report(Error);},Some(Err(Error)) if Error.is_cancelled()=>{},Some(Err(Error))=>self.Report(Failure::New("Connection.Task",Error.to_string())),None=>{}}}
                // The App holds a sender of each channel, so neither ends while it runs.
                Some(Update)=self.Updates.recv()=>self.Observed(Update),
                Some(Event)=self.AttentionEvents.recv()=>self.AttentionEvent(Event),
            }
        }
        self.LayoutChanged = true;
        self.SaveLayout()?;
        self.Persist()?;
        if self.TitleShown.take().is_some() {
            WriteTitle("")?;
        }
        if let Some(Herdr) = &mut self.Herdr {
            Herdr.Release()?;
        }
        // The anonymous Sessions this terminal showed are closed, which deletes them.
        let Anonymous: Vec<String> = self
            .Followers
            .iter()
            .filter(|(_, Follower)| {
                Follower.Projection.as_ref().is_some_and(|Projection| {
                    Projection.State.Snapshot()["Session"]["Anonymous"] == true
                })
            })
            .map(|(Id, _)| Id.clone())
            .collect();
        for Session in &Anonymous {
            self.Client
                .Request(ArmillaryClientOrchestration::Sessions::Lifecycle(
                    Session.clone(),
                    "Close".into(),
                ))
                .await?;
        }
        // Left in the lobby, the Session to return to stays the one selected last.
        Ok(Selection {
            Session: self
                .Session
                .clone()
                .or_else(|| self.LastSession.clone())
                .filter(|Session| !Anonymous.contains(Session)),
            Language: self.Locale.Language.into(),
        })
    }
}
/// Sets the terminal window title; an empty title returns it to the terminal.
fn WriteTitle(Title: &str) -> Result<()> {
    crossterm::execute!(std::io::stdout(), crossterm::terminal::SetTitle(Title)).map_err(IoError)
}
