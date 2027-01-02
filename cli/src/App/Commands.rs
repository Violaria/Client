//! The command grammar: `armillary <noun> <verb> [arguments]`. This table is
//! the single description of every command; the argument parser, the help
//! output and the dispatcher are all derived from it.
use crate::Messages::Message as M;

/// Help text of a command or parameter, resolved in the selected language.
pub type Label = fn() -> M<'static>;

#[derive(Clone, Copy)]
pub enum Form {
    Positional,
    Option,
    Flag,
    /// An option given any number of times.
    Repeated,
}
/// The values a parameter accepts.
#[derive(Clone, Copy)]
pub enum Accepts {
    Text,
    /// An unsigned decimal number of at least this value.
    Number(u64),
    /// One of the words of the command line.
    Choice(&'static [&'static str]),
    /// One of the names that are written alike everywhere, such as a configuration kind.
    Name(&'static [&'static str]),
    /// A memory operation path declared by the Protocol.
    MemoryOperation,
    /// A signed decimal number of degrees within this limit on either side.
    Degrees(f64),
}
#[derive(Clone, Copy)]
pub struct Parameter {
    pub Name: &'static str,
    pub Form: Form,
    pub Label: Label,
    pub Required: bool,
    pub Default: Option<&'static str>,
    pub Accepts: Accepts,
    pub Conflicts: &'static [&'static str],
    pub Requires: &'static [&'static str],
    /// The parameter is required unless this one is present.
    pub Unless: Option<&'static str>,
    /// The parameter is taken only with at least one of these.
    pub Needs: &'static [&'static str],
}
const fn Parameter(Name: &'static str, Form: Form, Label: Label) -> Parameter {
    Parameter {
        Name,
        Form,
        Label,
        Required: false,
        Default: None,
        Accepts: Accepts::Text,
        Conflicts: &[],
        Requires: &[],
        Unless: None,
        Needs: &[],
    }
}
const fn Positional(Name: &'static str, Label: Label) -> Parameter {
    Parameter(Name, Form::Positional, Label)
}
const fn Option(Name: &'static str, Label: Label) -> Parameter {
    Parameter(Name, Form::Option, Label)
}
const fn Flag(Name: &'static str, Label: Label) -> Parameter {
    Parameter(Name, Form::Flag, Label)
}
const fn Repeated(Name: &'static str, Label: Label) -> Parameter {
    Parameter(Name, Form::Repeated, Label)
}
impl Parameter {
    const fn Required(mut self) -> Self {
        self.Required = true;
        self
    }
    const fn Default(mut self, Value: &'static str) -> Self {
        self.Default = Some(Value);
        self
    }
    const fn Number(mut self, Least: u64) -> Self {
        self.Accepts = Accepts::Number(Least);
        self
    }
    const fn Degrees(mut self, Limit: f64) -> Self {
        self.Accepts = Accepts::Degrees(Limit);
        self
    }
    const fn Choice(mut self, Values: &'static [&'static str]) -> Self {
        self.Accepts = Accepts::Choice(Values);
        self
    }
    const fn Name(mut self, Values: &'static [&'static str]) -> Self {
        self.Accepts = Accepts::Name(Values);
        self
    }
    const fn Conflicts(mut self, Names: &'static [&'static str]) -> Self {
        self.Conflicts = Names;
        self
    }
    const fn Requires(mut self, Names: &'static [&'static str]) -> Self {
        self.Requires = Names;
        self
    }
    const fn Unless(mut self, Name: &'static str) -> Self {
        self.Unless = Some(Name);
        self
    }
    const fn Needs(mut self, Names: &'static [&'static str]) -> Self {
        self.Needs = Names;
        self
    }
}

/// What the dispatcher runs for a command. Each group is the complete set
/// of operations one dispatch step accepts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Operation {
    /// The tools of the project as an MCP server; no Host is contacted.
    ProjectServe,
    /// The terminal interface in a folder of another device.
    ProjectSsh,
    /// The plugins of project conversations; no Host is contacted.
    Plugin(PluginOperation),
    /// The task list of the project in the current directory; no Host is contacted.
    Task(TaskOperation),
    /// The enterprise identity for MCP servers; no Host is contacted.
    Identity(IdentityOperation),
    /// This device as a place Sessions work in.
    Device(DeviceOperation),
    /// This client itself; a check contacts the Host to report on it.
    Client(ClientOperation),
    Session(SessionOperation),
    Job(JobOperation),
    Catalog(CatalogOperation),
    Module(Module),
    /// Saved before any Host is contacted.
    LanguageSet,
    /// Saved before any Host is contacted.
    LocationSet,
    /// The stage in front of the sky clock; no Host is contacted.
    Stage(StageOperation),
    /// Stores a key after the Host accepts it.
    AuthLogin,
    /// Removes the stored key; no Host is contacted.
    AuthLogout,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PluginOperation {
    List,
    Validate,
    Install,
    Uninstall,
    Enable,
    Disable,
    Update,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TaskOperation {
    Create,
    List,
    Get,
    Update,
    Path,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClientOperation {
    Check,
    Failures,
    Completion,
    Statistics,
    Review,
    ReleaseNotes,
    Update,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DeviceOperation {
    Sandboxes,
    Sandbox,
    Connections,
    IssuePairing,
    RevokePairing,
    Verify,
    Join,
    Revoke,
    AddPhone,
    RemovePhone,
    PhoneList,
    PhoneGet,
    PhoneClaim,
    PhoneRetire,
    PhoneRebind,
    PhoneControl,
    PhoneServe,
    PhoneReview,
    PhoneReconcile,
    PausePhone,
    TakeoverPhone,
    ReturnPhone,
    AddProgram,
    RemoveProgram,
    Programs,
    TransferPort,
    InputModules,
    SetInputModule,
    AddAddress,
    RemoveAddress,
    Addresses,
    Transfers,
    ShellAccess,
    Shell,
    Shells,
    Connect,
    Background,
    Startup,
    List,
    Rename,
    Forget,
    Mount,
    Unmount,
    Mounts,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IdentityOperation {
    Setup,
    Login,
    Show,
    Clear,
}
/// The elements of the stage in front of the sky clock.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StageOperation {
    List,
    Show,
    Enable,
    Disable,
    Configure,
}
/// Sessions, their Runs and approvals, and the interactive terminal.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SessionOperation {
    List,
    Create,
    Select,
    Get,
    Tasks,
    History,
    Language,
    Branch,
    ImportHistory,
    Lifecycle,
    Rename,
    Tag,
    Move,
    Watch,
    Compact,
    RunStart,
    WorkflowStart,
    RunPending,
    RunRetry,
    RunCancel,
    RunResolve,
    ApprovalList,
    ApprovalDecide,
    TerminalOpen,
    Export,
}
/// Jobs, workflows and artifacts of one Session.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JobOperation {
    Notice,
    List,
    Get,
    Output,
    Observe,
    Interact,
    Cancel,
    Reconcile,
    WorkflowNodes,
    WorkflowCheck,
    WorkflowSignal,
    WorkflowReconcile,
    WorkflowActivity,
    WorkflowResume,
    ArtifactExport,
    ArtifactImport,
    MediaList,
}
/// Configuration revisions and the Host's read-only catalogs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CatalogOperation {
    ConfigList,
    ConfigGet,
    ConfigPublish,
    ConfigDelete,
    ConfigPublication,
    SkillList,
    CapabilityList,
    DriverList,
}
/// A module that interprets the verbs of its own noun.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Module {
    Candidate,
    Agent,
    Cron,
    Input,
    Trigger,
    Gateway,
    Credential,
    Mcp,
    Hook,
    Permission,
    Research,
    Memory,
    Draft,
    /// Identity, principals, keys, model calls and Recipe runs.
    ClientApi,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Conversation,
    SessionWork,
    Models,
    Configuration,
    MemoryResearch,
    Access,
    Client,
}
impl Group {
    pub const Order: [Self; 7] = [
        Self::Conversation,
        Self::SessionWork,
        Self::Models,
        Self::Configuration,
        Self::MemoryResearch,
        Self::Access,
        Self::Client,
    ];
    pub fn Label(self) -> M<'static> {
        match self {
            Self::Conversation => M::GroupConversation,
            Self::SessionWork => M::GroupSessionWork,
            Self::Models => M::GroupModels,
            Self::Configuration => M::GroupConfiguration,
            Self::MemoryResearch => M::GroupMemoryResearch,
            Self::Access => M::GroupAccess,
            Self::Client => M::GroupClient,
        }
    }
}
pub struct Noun {
    pub Name: &'static str,
    pub Label: Label,
    pub Group: Group,
}
pub struct CommandSpec {
    pub Noun: &'static str,
    pub Verb: &'static str,
    pub Label: Label,
    pub Parameters: &'static [Parameter],
    pub Operation: Operation,
}
const fn Command(
    Noun: &'static str,
    Verb: &'static str,
    Label: Label,
    Parameters: &'static [Parameter],
    Operation: Operation,
) -> CommandSpec {
    CommandSpec {
        Noun,
        Verb,
        Label,
        Parameters,
        Operation,
    }
}

pub const NounTable: &[Noun] = &[
    Noun {
        Name: "Project",
        Label: || M::ProjectOpen,
        Group: Group::Conversation,
    },
    Noun {
        Name: "Plugin",
        Label: || M::PluginList,
        Group: Group::Conversation,
    },
    Noun {
        Name: "Task",
        Label: || M::TaskList,
        Group: Group::Conversation,
    },
    Noun {
        Name: "Session",
        Label: || M::Sessions,
        Group: Group::Conversation,
    },
    Noun {
        Name: "Run",
        Label: || M::CommandRun,
        Group: Group::Conversation,
    },
    Noun {
        Name: "Approval",
        Label: || M::CommandApproval,
        Group: Group::Conversation,
    },
    Noun {
        Name: "Permission",
        Label: || M::PermissionRuleTitle,
        Group: Group::Conversation,
    },
    Noun {
        Name: "Input",
        Label: || M::Inputs,
        Group: Group::Conversation,
    },
    Noun {
        Name: "Attention",
        Label: || M::CommandAttention,
        Group: Group::Conversation,
    },
    Noun {
        Name: "Job",
        Label: || M::Jobs,
        Group: Group::SessionWork,
    },
    Noun {
        Name: "Workflow",
        Label: || M::CommandWorkflow,
        Group: Group::SessionWork,
    },
    Noun {
        Name: "Agent",
        Label: || M::Agents,
        Group: Group::SessionWork,
    },
    Noun {
        Name: "Cron",
        Label: || M::Crons,
        Group: Group::SessionWork,
    },
    Noun {
        Name: "Candidate",
        Label: || M::Candidates,
        Group: Group::SessionWork,
    },
    Noun {
        Name: "Artifact",
        Label: || M::CommandArtifact,
        Group: Group::SessionWork,
    },
    Noun {
        Name: "Worktree",
        Label: || M::Worktrees,
        Group: Group::SessionWork,
    },
    Noun {
        Name: "Skill",
        Label: || M::SkillCommands,
        Group: Group::SessionWork,
    },
    Noun {
        Name: "Capability",
        Label: || M::Composition,
        Group: Group::SessionWork,
    },
    Noun {
        Name: "Recipe",
        Label: || M::CommandRecipe,
        Group: Group::Models,
    },
    Noun {
        Name: "Model",
        Label: || M::CallModels,
        Group: Group::Models,
    },
    Noun {
        Name: "Call",
        Label: || M::CommandCall,
        Group: Group::Models,
    },
    Noun {
        Name: "Config",
        Label: || M::CommandConfig,
        Group: Group::Configuration,
    },
    Noun {
        Name: "Draft",
        Label: || M::RecipeEditorTitle,
        Group: Group::Configuration,
    },
    Noun {
        Name: "Driver",
        Label: || M::Drivers,
        Group: Group::Configuration,
    },
    Noun {
        Name: "Gateway",
        Label: || M::GatewayHelp,
        Group: Group::Configuration,
    },
    Noun {
        Name: "Credential",
        Label: || M::CommandCredential,
        Group: Group::Configuration,
    },
    Noun {
        Name: "Mcp",
        Label: || M::McpHelp,
        Group: Group::Configuration,
    },
    Noun {
        Name: "Hook",
        Label: || M::HookHelp,
        Group: Group::Configuration,
    },
    Noun {
        Name: "Trigger",
        Label: || M::Triggers,
        Group: Group::Configuration,
    },
    Noun {
        Name: "Memory",
        Label: || M::SourceMemoryTitle,
        Group: Group::MemoryResearch,
    },
    Noun {
        Name: "Research",
        Label: || M::ResearchHelp,
        Group: Group::MemoryResearch,
    },
    Noun {
        Name: "Auth",
        Label: || M::CommandAuth,
        Group: Group::Access,
    },
    Noun {
        Name: "Principal",
        Label: || M::CommandPrincipal,
        Group: Group::Access,
    },
    Noun {
        Name: "Key",
        Label: || M::CommandKey,
        Group: Group::Access,
    },
    Noun {
        Name: "Phone",
        Label: || M::PhoneNoun,
        Group: Group::Client,
    },
    Noun {
        Name: "Device",
        Label: || M::DeviceNoun,
        Group: Group::Client,
    },
    Noun {
        Name: "Sandbox",
        Label: || M::SandboxTitle,
        Group: Group::Client,
    },
    Noun {
        Name: "Client",
        Label: || M::ClientNoun,
        Group: Group::Client,
    },
    Noun {
        Name: "Language",
        Label: || M::CommandLanguage,
        Group: Group::Client,
    },
    Noun {
        Name: "Location",
        Label: || M::CommandLocation,
        Group: Group::Client,
    },
    Noun {
        Name: "Stage",
        Label: || M::CommandStage,
        Group: Group::Client,
    },
];

const Decisions: &[&str] = &["Approve", "Deny"];
const RuleScopes: &[&str] = &["Session", "Workspace"];
const RunOutcomes: &[&str] = &["Unknown", "Applied", "NotApplied"];
const Session: Parameter = Positional("Session", || M::SessionId).Required();
const StageElement: Parameter =
    Positional("Element", || M::StageElement).Choice(&crate::Sky::StageRendering::Element::Names);
const SelectedSession: Parameter = Positional("Session", || M::SessionId);
const Job: Parameter = Positional("Id", || M::JobId).Required();
const Key: Parameter = Option("Key", || M::Key);
const IdempotencyKey: Parameter = Option("Key", || M::IdempotencyKey);
const After: Parameter = Option("After", || M::After);
const Cursor: Parameter = Option("After", || M::After).Number(0);
const AttemptOf: Parameter = Option("AttemptOf", || M::AttemptOf);
const Detach: Parameter = Flag("Detach", || M::Detach);
const WorktreeName: Parameter = Option("Worktree", || M::WorktreeName);
const Revision: Parameter = Option("Revision", || M::Revision);
const File: Parameter = Option("File", || M::File).Required();
const Kind: Parameter = Positional("Kind", || M::Kind)
    .Required()
    .Name(&crate::Registry::AllConfigurationKindNames);
const Identifier: Parameter = Positional("Id", || M::Identifier).Required();

const Agent: Parameter = Positional("Agent", || M::AgentId).Required();
const Execution: Parameter = Positional("Execution", || M::AgentExecution).Required();
const Cron: Parameter = Positional("Id", || M::CronId).Required();
const Input: Parameter = Positional("Id", || M::InputId).Required();
const TriggerFile: Parameter = Option("File", || M::TriggerRequestFile).Required();
const Attempt: Parameter = Positional("Attempt", || M::CandidateAttempt).Required();
const CandidateDigest: Parameter = Option("Digest", || M::CandidateDigest).Required();

const GatewayId: Parameter = Positional("Id", || M::Instance).Required();
const GatewayRevision: Parameter = Option("Revision", || M::Revision);
const GatewayLimit: Parameter = Option("Limit", || M::GatewayList).Default("50");
const Reference: Parameter = Positional("Reference", || M::GatewayCredential).Required();
const UsageStates: &[&str] = &[
    "Prepared",
    "Dispatched",
    "Streaming",
    "Settled",
    "Cancelled",
    "Uncertain",
];

const ResearchRevision: Parameter = Option("Revision", || M::Revision).Default("1").Number(1);
const Evidence: Parameter = Positional("Evidence", || M::ResearchEvidence).Required();

const Archive: Parameter = Option("Archive", || M::SourceMemoryArchives).Required();
const ArchiveRevision: Parameter = Option("Revision", || M::Revision).Default("1");
const Workspace: Parameter = Option("Workspace", || M::Workspace).Required();
const Source: Parameter = Option("Source", || M::SourceMemorySourceId).Required();
const PageLimit: Parameter = Option("Limit", || M::SourceMemorySources).Default("100");

const Principal: Parameter = Positional("Principal", || M::PrincipalId).Required();
const KeyId: Parameter = Positional("KeyId", || M::KeyId).Required();
const NameOption: Parameter = Option("Name", || M::DisplayName).Required();
const Scope: Parameter = Repeated("Scope", || M::AccessScope).Name(ArmillaryProtocol::Scopes);
const ModelsGrant: Parameter = Option("Models", || M::AccessModels);
const RecipesGrant: Parameter = Option("Recipes", || M::AccessRecipes);
const PhonesGrant: Parameter = Option("Phones", || M::PhoneNoun);
const WorkspacesGrant: Parameter = Option("Workspaces", || M::AccessWorkspaces);
const Control: Parameter = Repeated("Control", || M::ControlValue);
const CallModel: Parameter = Positional("Model", || M::ModelId).Required();
const Call: Parameter = Positional("Call", || M::CallId).Required();
const SeenCursor: Parameter = Positional("Cursor", || M::SeenCursor).Required();
const CallMessage: Parameter = Positional("Message", || M::Message).Unless("File");
const CallFile: Parameter = Option("File", || M::CallRequestFile).Conflicts(&["Message"]);
const CallSystem: Parameter = Option("System", || M::CallSystem);
const CallAfter: Parameter = Option("After", || M::CallAfter);
const MaxOutput: Parameter = Option("MaxOutputTokens", || M::MaxOutputTokens).Number(1);
const OutputSchema: Parameter = Option("OutputSchema", || M::OutputSchemaFile);

const ModelKind: Parameter = Positional("Kind", || M::Kind)
    .Required()
    .Name(&crate::ModelEditor::KindNameTable);
const Pointer: Parameter = Positional("Pointer", || M::RecipeEditorPointer).Required();

const Plugin: Parameter = Positional("Plugin", || M::PluginName).Required();
const ClientApi: Operation = Operation::Module(Module::ClientApi);

pub const Commands: &[CommandSpec] = &[
    Command(
        "Project",
        "Open",
        || M::ProjectOpen,
        &[SelectedSession, Option("Keys", || M::TuiKeys)],
        Operation::Session(SessionOperation::TerminalOpen),
    ),
    Command(
        "Project",
        "Serve",
        || M::ProjectServe,
        &[Flag("Changes", || M::ProjectServeChanges)],
        Operation::ProjectServe,
    ),
    Command(
        "Project",
        "Ssh",
        || M::ProjectSsh,
        &[
            Positional("Host", || M::ProjectSshHost).Required(),
            Positional("Directory", || M::ProjectSshDirectory).Default("~"),
        ],
        Operation::ProjectSsh,
    ),
    Command(
        "Plugin",
        "List",
        || M::PluginList,
        &[],
        Operation::Plugin(PluginOperation::List),
    ),
    Command(
        "Plugin",
        "Validate",
        || M::PluginValidate,
        &[Positional("Path", || M::PluginPath).Required()],
        Operation::Plugin(PluginOperation::Validate),
    ),
    Command(
        "Plugin",
        "Install",
        || M::PluginInstall,
        &[Positional("Source", || M::PluginSource).Required()],
        Operation::Plugin(PluginOperation::Install),
    ),
    Command(
        "Plugin",
        "Uninstall",
        || M::PluginUninstall,
        &[Plugin],
        Operation::Plugin(PluginOperation::Uninstall),
    ),
    Command(
        "Plugin",
        "Enable",
        || M::PluginEnable,
        &[Plugin],
        Operation::Plugin(PluginOperation::Enable),
    ),
    Command(
        "Plugin",
        "Disable",
        || M::PluginDisable,
        &[Positional("Plugin", || M::PluginName)],
        Operation::Plugin(PluginOperation::Disable),
    ),
    Command(
        "Plugin",
        "Update",
        || M::PluginUpdate,
        &[Plugin],
        Operation::Plugin(PluginOperation::Update),
    ),
    Command(
        "Task",
        "Create",
        || M::TaskCreate,
        &[
            Positional("Subject", || M::TaskSubject).Required(),
            Option("Description", || M::TaskDescription),
        ],
        Operation::Task(TaskOperation::Create),
    ),
    Command(
        "Task",
        "List",
        || M::TaskList,
        &[],
        Operation::Task(TaskOperation::List),
    ),
    Command(
        "Task",
        "Get",
        || M::TaskGet,
        &[Positional("Id", || M::TaskId).Required()],
        Operation::Task(TaskOperation::Get),
    ),
    Command(
        "Task",
        "Update",
        || M::TaskUpdate,
        &[
            Positional("Id", || M::TaskId).Required(),
            Option("Subject", || M::TaskSubject),
            Option("Description", || M::TaskDescription),
            Option("Status", || M::TaskStatus).Choice(&[
                "Pending",
                "InProgress",
                "Completed",
                "Deleted",
            ]),
        ],
        Operation::Task(TaskOperation::Update),
    ),
    Command(
        "Task",
        "Path",
        || M::TaskPath,
        &[],
        Operation::Task(TaskOperation::Path),
    ),
    Command("Auth", "Whoami", || M::AuthWhoami, &[], ClientApi),
    Command(
        "Auth",
        "Login",
        || M::AuthLogin,
        &[
            Option("File", || M::KeyInputFile),
            Flag("Stdin", || M::KeyInputStdin).Conflicts(&["File"]),
        ],
        Operation::AuthLogin,
    ),
    Command(
        "Auth",
        "Logout",
        || M::AuthLogout,
        &[],
        Operation::AuthLogout,
    ),
    Command(
        "Principal",
        "List",
        || M::PrincipalList,
        &[After],
        ClientApi,
    ),
    Command(
        "Principal",
        "Get",
        || M::PrincipalGet,
        &[Principal],
        ClientApi,
    ),
    Command(
        "Principal",
        "Create",
        || M::PrincipalCreate,
        &[
            Positional("Id", || M::PrincipalId).Required(),
            NameOption,
            Scope,
            ModelsGrant,
            RecipesGrant,
            WorkspacesGrant,
            PhonesGrant,
        ],
        ClientApi,
    ),
    Command(
        "Principal",
        "Access",
        || M::PrincipalAccessSet,
        &[
            Principal,
            Scope,
            ModelsGrant,
            RecipesGrant,
            WorkspacesGrant,
            PhonesGrant,
        ],
        ClientApi,
    ),
    Command(
        "Principal",
        "Disable",
        || M::PrincipalDisable,
        &[Principal],
        ClientApi,
    ),
    Command(
        "Principal",
        "Enable",
        || M::PrincipalEnable,
        &[Principal],
        ClientApi,
    ),
    Command("Key", "List", || M::KeyList, &[Principal, After], ClientApi),
    Command("Key", "Get", || M::KeyGet, &[Principal, KeyId], ClientApi),
    Command(
        "Key",
        "Create",
        || M::KeyCreate,
        &[
            Principal,
            NameOption,
            Option("ExpiresAt", || M::KeyExpiresAt),
            Scope,
            ModelsGrant,
            RecipesGrant,
            WorkspacesGrant,
            PhonesGrant,
        ],
        ClientApi,
    ),
    Command(
        "Key",
        "Revoke",
        || M::KeyRevoke,
        &[Principal, KeyId],
        ClientApi,
    ),
    Command("Model", "List", || M::CallModels, &[After], ClientApi),
    Command("Model", "Get", || M::CallModel, &[CallModel], ClientApi),
    Command(
        "Call",
        "Create",
        || M::CallCreate,
        &[
            CallModel,
            CallMessage,
            CallFile,
            CallSystem,
            Control,
            MaxOutput,
            CallAfter,
            OutputSchema,
            IdempotencyKey,
            Detach,
        ],
        ClientApi,
    ),
    Command(
        "Call",
        "Preview",
        || M::CallPreview,
        &[
            CallModel,
            CallMessage,
            CallFile,
            CallSystem,
            Control,
            MaxOutput,
            CallAfter,
            OutputSchema,
        ],
        ClientApi,
    ),
    Command(
        "Attention",
        "List",
        || M::AttentionList,
        &[After],
        ClientApi,
    ),
    Command(
        "Attention",
        "Watch",
        || M::AttentionWatch,
        &[Cursor],
        ClientApi,
    ),
    Command(
        "Attention",
        "Seen",
        || M::AttentionSeen,
        &[Session, SeenCursor],
        ClientApi,
    ),
    Command("Call", "List", || M::CallList, &[After], ClientApi),
    Command("Call", "Get", || M::CallGet, &[Call], ClientApi),
    Command("Call", "Watch", || M::CallWatch, &[Call], ClientApi),
    Command("Call", "Cancel", || M::CallCancel, &[Call], ClientApi),
    Command("Recipe", "Save", || M::RecipeFamilySave, &[File], ClientApi),
    Command("Recipe", "List", || M::RecipeList, &[After], ClientApi),
    Command(
        "Recipe",
        "Get",
        || M::RecipeGet,
        &[Positional("Recipe", || M::Recipe).Required()],
        ClientApi,
    ),
    Command(
        "Recipe",
        "Run",
        || M::RecipeRun,
        &[
            Positional("Recipe", || M::Recipe).Required(),
            Positional("Message", || M::Message).Required(),
            Workspace,
            Option("Model", || M::SessionModel),
            Control,
            WorktreeName,
            IdempotencyKey,
            Detach,
        ],
        ClientApi,
    ),
    Command(
        "Worktree",
        "List",
        || M::WorktreeList,
        &[Option("Workspace", || M::WorktreeWorkspace).Required()],
        ClientApi,
    ),
    Command(
        "Worktree",
        "Remove",
        || M::WorktreeRemove,
        &[
            Positional("Worktree", || M::WorktreeId).Required(),
            Flag("Discard", || M::WorktreeDiscard),
        ],
        ClientApi,
    ),
    Command(
        "Session",
        "List",
        || M::Sessions,
        &[],
        Operation::Session(SessionOperation::List),
    ),
    Command(
        "Session",
        "Create",
        || M::Create,
        &[
            Option("Recipe", || M::Recipe).Required(),
            Revision,
            Option("Workspace", || M::Workspace).Required(),
            Option("Model", || M::SessionModel),
            Control,
            WorktreeName,
        ],
        Operation::Session(SessionOperation::Create),
    ),
    Command(
        "Session",
        "Select",
        || M::Select,
        &[Session],
        Operation::Session(SessionOperation::Select),
    ),
    Command(
        "Session",
        "Get",
        || M::Show,
        &[SelectedSession],
        Operation::Session(SessionOperation::Get),
    ),
    Command(
        "Session",
        "Tasks",
        || M::SessionTasks,
        &[SelectedSession],
        Operation::Session(SessionOperation::Tasks),
    ),
    Command(
        "Session",
        "History",
        || M::SessionHistory,
        &[
            SelectedSession,
            Option("Before", || M::HistoryBefore),
            Option("Text", || M::HistoryText),
        ],
        Operation::Session(SessionOperation::History),
    ),
    Command(
        "Session",
        "Language",
        || M::WorkspaceLanguage,
        &[
            SelectedSession,
            Option("Path", || M::WorkspaceLanguagePath).Required(),
            Option("Kind", || M::WorkspaceLanguageKind)
                .Choice(&["Hover", "Definition", "DocumentSymbols"])
                .Required(),
            Option("Line", || M::WorkspaceLanguageLine),
            Option("Character", || M::WorkspaceLanguageCharacter),
        ],
        Operation::Session(SessionOperation::Language),
    ),
    Command(
        "Session",
        "Branch",
        || M::HistoryBranch,
        &[
            SelectedSession,
            Option("Through", || M::HistoryThrough).Required(),
            IdempotencyKey,
        ],
        Operation::Session(SessionOperation::Branch),
    ),
    Command(
        "Session",
        "Export",
        || M::ExportSession,
        &[SelectedSession, Positional("File", || M::ExportFile)],
        Operation::Session(SessionOperation::Export),
    ),
    Command(
        "Session",
        "ImportHistory",
        || M::HistoryImport,
        &[SelectedSession, File, Option("Agent", || M::HistoryAgent)],
        Operation::Session(SessionOperation::ImportHistory),
    ),
    Command(
        "Session",
        "Rename",
        || M::SessionRename,
        &[SelectedSession, Option("Name", || M::SessionNameOption)],
        Operation::Session(SessionOperation::Rename),
    ),
    Command(
        "Session",
        "Tag",
        || M::SessionTag,
        &[SelectedSession, Repeated("Tag", || M::SessionTagOption)],
        Operation::Session(SessionOperation::Tag),
    ),
    Command(
        "Session",
        "Move",
        || M::SessionMove,
        &[SelectedSession, Option("Worktree", || M::SessionMoveOption)],
        Operation::Session(SessionOperation::Move),
    ),
    Command(
        "Session",
        "Pause",
        || M::Pause,
        &[SelectedSession],
        Operation::Session(SessionOperation::Lifecycle),
    ),
    Command(
        "Session",
        "Resume",
        || M::Resume,
        &[SelectedSession],
        Operation::Session(SessionOperation::Lifecycle),
    ),
    Command(
        "Session",
        "Close",
        || M::Close,
        &[SelectedSession],
        Operation::Session(SessionOperation::Lifecycle),
    ),
    Command(
        "Session",
        "Watch",
        || M::Watch,
        &[SelectedSession, After, Option("Run", || M::FilterRun)],
        Operation::Session(SessionOperation::Watch),
    ),
    Command(
        "Session",
        "Compact",
        || M::Compact,
        &[
            Session,
            Option("Instructions", || M::CompactInstructions),
            Option("Checkpoint", || M::CompactCheckpoint)
                .Requires(&["SourceDigest"])
                .Conflicts(&["Instructions"]),
            Option("SourceDigest", || M::CompactSourceDigest).Requires(&["Checkpoint"]),
            Key,
            AttemptOf,
            Detach,
        ],
        Operation::Session(SessionOperation::Compact),
    ),
    Command(
        "Run",
        "Start",
        || M::Send,
        &[
            Session,
            Positional("Message", || M::Message).Required(),
            Key,
            AttemptOf,
            Control,
            Detach,
        ],
        Operation::Session(SessionOperation::RunStart),
    ),
    Command(
        "Run",
        "Pending",
        || M::PendingSubmission,
        &[SelectedSession],
        Operation::Session(SessionOperation::RunPending),
    ),
    Command(
        "Run",
        "Retry",
        || M::RetrySubmission,
        &[Session, Detach],
        Operation::Session(SessionOperation::RunRetry),
    ),
    Command(
        "Run",
        "Cancel",
        || M::Cancel,
        &[Positional("Run", || M::RunId).Required()],
        Operation::Session(SessionOperation::RunCancel),
    ),
    Command(
        "Run",
        "Resolve",
        || M::RunResolve,
        &[
            Positional("Run", || M::RunId).Required(),
            Positional("Outcome", || M::RunResolveOutcome)
                .Required()
                .Choice(RunOutcomes),
            Option("Note", || M::JobReconcileNote),
        ],
        Operation::Session(SessionOperation::RunResolve),
    ),
    Command(
        "Permission",
        "List",
        || M::PermissionRuleListCommand,
        &[],
        Operation::Module(Module::Permission),
    ),
    Command(
        "Permission",
        "Allow",
        || M::PermissionRuleAllow,
        &[
            Positional("Tool", || M::PermissionRuleToolName).Required(),
            Workspace,
            Option("Session", || M::SessionId),
            Option("Command", || M::PermissionRuleCommand),
            Flag("More", || M::PermissionRuleMore),
            Flag("ReadOnly", || M::PermissionRuleReadOnly),
            Option("Path", || M::PermissionRulePath),
            Option("Device", || M::PermissionRuleDevice),
            Repeated("Recipient", || M::PermissionRuleRecipient),
        ],
        Operation::Module(Module::Permission),
    ),
    Command(
        "Permission",
        "Remove",
        || M::PermissionRuleRemove,
        &[Positional("Rule", || M::PermissionRuleId).Required()],
        Operation::Module(Module::Permission),
    ),
    Command(
        "Approval",
        "List",
        || M::ApprovalList,
        &[SelectedSession],
        Operation::Session(SessionOperation::ApprovalList),
    ),
    Command(
        "Approval",
        "Decide",
        || M::Approve,
        &[
            Positional("Approval", || M::ApprovalId).Required(),
            Positional("Decision", || M::Decision)
                .Required()
                .Choice(Decisions),
            Option("Digest", || M::PreviewDigest),
            Option("Remember", || M::ApprovalRemember).Choice(RuleScopes),
            Repeated("Answer", || M::ApprovalAnswer),
        ],
        Operation::Session(SessionOperation::ApprovalDecide),
    ),
    Command(
        "Input",
        "List",
        || M::Inputs,
        &[Session],
        Operation::Module(Module::Input),
    ),
    Command(
        "Input",
        "Get",
        || M::Show,
        &[Session, Input],
        Operation::Module(Module::Input),
    ),
    Command(
        "Input",
        "Withdraw",
        || M::InputWithdraw,
        &[Session, Input],
        Operation::Module(Module::Input),
    ),
    Command(
        "Input",
        "Pending",
        || M::InputPending,
        &[Session],
        Operation::Module(Module::Input),
    ),
    Command(
        "Input",
        "Retry",
        || M::InputRetry,
        &[Session],
        Operation::Module(Module::Input),
    ),
    Command(
        "Input",
        "Send",
        || M::InputAdd,
        &[
            Session,
            Positional("Input", || M::Message)
                .Unless("File")
                .Conflicts(&["File"]),
            Option("File", || M::File),
            Option("Priority", || M::InputPriority)
                .Default("Next")
                .Choice(&["Now", "Next", "Later"]),
            Key,
        ],
        Operation::Module(Module::Input),
    ),
    Command(
        "Job",
        "List",
        || M::Jobs,
        &[Session, Option("Before", || M::JobBefore)],
        Operation::Job(JobOperation::List),
    ),
    Command(
        "Job",
        "Get",
        || M::Job,
        &[Session, Job],
        Operation::Job(JobOperation::Get),
    ),
    Command(
        "Job",
        "Notice",
        || M::JobNotice,
        &[Session, Job],
        Operation::Job(JobOperation::Notice),
    ),
    Command(
        "Job",
        "Output",
        || M::JobOutput,
        &[Session, Job, After],
        Operation::Job(JobOperation::Output),
    ),
    Command(
        "Job",
        "Cancel",
        || M::CancelJob,
        &[Session, Job],
        Operation::Job(JobOperation::Cancel),
    ),
    Command(
        "Job",
        "Observe",
        || M::ObserveJob,
        &[Session, Job, After],
        Operation::Job(JobOperation::Observe),
    ),
    Command(
        "Job",
        "Interact",
        || M::InteractJob,
        &[
            Session,
            Job,
            Option("File", || M::JobInteractionFile).Required(),
        ],
        Operation::Job(JobOperation::Interact),
    ),
    Command(
        "Job",
        "Reconcile",
        || M::ReconcileJob,
        &[
            Session,
            Job,
            Option("File", || M::JobReconcileFile).Required(),
        ],
        Operation::Job(JobOperation::Reconcile),
    ),
    Command(
        "Workflow",
        "Nodes",
        || M::WorkflowNodes,
        &[],
        Operation::Job(JobOperation::WorkflowNodes),
    ),
    Command(
        "Workflow",
        "Check",
        || M::WorkflowCheck,
        &[Option("File", || M::WorkflowCheckFile).Required()],
        Operation::Job(JobOperation::WorkflowCheck),
    ),
    Command(
        "Workflow",
        "Start",
        || M::WorkflowStart,
        &[
            Session,
            Option("File", || M::WorkflowStartFile).Required(),
            Key,
            Detach,
        ],
        Operation::Session(SessionOperation::WorkflowStart),
    ),
    Command(
        "Workflow",
        "Signal",
        || M::WorkflowSignal,
        &[
            Session,
            Job,
            Option("File", || M::WorkflowSignalFile).Required(),
        ],
        Operation::Job(JobOperation::WorkflowSignal),
    ),
    Command(
        "Workflow",
        "Reconcile",
        || M::WorkflowReconcile,
        &[
            Session,
            Job,
            Positional("Sequence", || M::ActivitySequence).Required(),
            Option("File", || M::WorkflowReconcileFile).Required(),
        ],
        Operation::Job(JobOperation::WorkflowReconcile),
    ),
    Command(
        "Workflow",
        "Activity",
        || M::WorkflowActivity,
        &[
            Session,
            Job,
            Positional("Path", || M::ActivityPath).Required(),
            After,
        ],
        Operation::Job(JobOperation::WorkflowActivity),
    ),
    Command(
        "Workflow",
        "Resume",
        || M::ResumeWorkflow,
        &[Session, Job],
        Operation::Job(JobOperation::WorkflowResume),
    ),
    Command(
        "Agent",
        "List",
        || M::Agents,
        &[Session],
        Operation::Module(Module::Agent),
    ),
    Command(
        "Agent",
        "Get",
        || M::Show,
        &[Session, Agent],
        Operation::Module(Module::Agent),
    ),
    Command(
        "Agent",
        "Executions",
        || M::AgentExecutions,
        &[Session, Agent, Cursor],
        Operation::Module(Module::Agent),
    ),
    Command(
        "Agent",
        "Inbox",
        || M::AgentInbox,
        &[Session, Agent, Cursor],
        Operation::Module(Module::Agent),
    ),
    Command(
        "Agent",
        "Execution",
        || M::AgentExecution,
        &[Session, Agent, Execution],
        Operation::Module(Module::Agent),
    ),
    Command(
        "Agent",
        "Activities",
        || M::AgentActivities,
        &[Session, Agent, Execution, Cursor],
        Operation::Module(Module::Agent),
    ),
    Command(
        "Agent",
        "Transcript",
        || M::AgentTranscript,
        &[Session, Agent, Execution, Cursor],
        Operation::Module(Module::Agent),
    ),
    Command(
        "Agent",
        "Watch",
        || M::AgentWatch,
        &[Session, Agent, Execution],
        Operation::Module(Module::Agent),
    ),
    Command(
        "Agent",
        "Start",
        || M::AgentStart,
        &[Session, File, IdempotencyKey],
        Operation::Module(Module::Agent),
    ),
    Command(
        "Agent",
        "Continue",
        || M::AgentContinue,
        &[Session, Agent, File, IdempotencyKey],
        Operation::Module(Module::Agent),
    ),
    Command(
        "Agent",
        "Send",
        || M::AgentSend,
        &[
            Session,
            Agent,
            Positional("Input", || M::AgentNewInput)
                .Unless("File")
                .Conflicts(&["File"]),
            Option("File", || M::File),
            IdempotencyKey,
        ],
        Operation::Module(Module::Agent),
    ),
    Command(
        "Agent",
        "Stop",
        || M::AgentStop,
        &[Session, Agent, IdempotencyKey],
        Operation::Module(Module::Agent),
    ),
    Command(
        "Agent",
        "Recover",
        || M::AgentRecover,
        &[Session, Agent, Execution, IdempotencyKey],
        Operation::Module(Module::Agent),
    ),
    Command(
        "Agent",
        "Reconcile",
        || M::AgentReconcile,
        &[Session, Agent, Execution, File, IdempotencyKey],
        Operation::Module(Module::Agent),
    ),
    Command(
        "Agent",
        "Decide",
        || M::Approve,
        &[
            Session,
            Agent,
            Execution,
            Positional("Approval", || M::ApprovalId).Required(),
            Positional("Decision", || M::Decision)
                .Required()
                .Choice(Decisions),
            Option("Digest", || M::PreviewDigest),
        ],
        Operation::Module(Module::Agent),
    ),
    Command(
        "Agent",
        "Pending",
        || M::AgentPending,
        &[Session],
        Operation::Module(Module::Agent),
    ),
    Command(
        "Agent",
        "Retry",
        || M::AgentRetry,
        &[Session],
        Operation::Module(Module::Agent),
    ),
    Command(
        "Cron",
        "List",
        || M::Crons,
        &[Session],
        Operation::Module(Module::Cron),
    ),
    Command(
        "Cron",
        "Get",
        || M::Show,
        &[Session, Cron],
        Operation::Module(Module::Cron),
    ),
    Command(
        "Cron",
        "Create",
        || M::CronCreate,
        &[Session, File, IdempotencyKey],
        Operation::Module(Module::Cron),
    ),
    Command(
        "Cron",
        "Delete",
        || M::CronDelete,
        &[Session, Cron],
        Operation::Module(Module::Cron),
    ),
    Command(
        "Cron",
        "Decide",
        || M::CronReview,
        &[
            Session,
            Cron,
            Positional("Action", || M::CronDecision)
                .Required()
                .Choice(&["Run", "Skip"]),
        ],
        Operation::Module(Module::Cron),
    ),
    Command(
        "Cron",
        "Fires",
        || M::CronFires,
        &[Session, Cron, Option("Before", || M::Before)],
        Operation::Module(Module::Cron),
    ),
    Command(
        "Cron",
        "Pending",
        || M::CronPending,
        &[Session],
        Operation::Module(Module::Cron),
    ),
    Command(
        "Cron",
        "Retry",
        || M::CronRetry,
        &[Session],
        Operation::Module(Module::Cron),
    ),
    Command(
        "Trigger",
        "List",
        || M::Triggers,
        &[],
        Operation::Module(Module::Trigger),
    ),
    Command(
        "Trigger",
        "Get",
        || M::Show,
        &[Identifier],
        Operation::Module(Module::Trigger),
    ),
    Command(
        "Trigger",
        "Publish",
        || M::TriggerPublish,
        &[TriggerFile],
        Operation::Module(Module::Trigger),
    ),
    Command(
        "Trigger",
        "Preview",
        || M::TriggerPreview,
        &[TriggerFile],
        Operation::Module(Module::Trigger),
    ),
    Command(
        "Trigger",
        "State",
        || M::TriggerState,
        &[Identifier, TriggerFile],
        Operation::Module(Module::Trigger),
    ),
    Command(
        "Trigger",
        "Event",
        || M::TriggerEvent,
        &[Identifier, TriggerFile],
        Operation::Module(Module::Trigger),
    ),
    Command(
        "Trigger",
        "History",
        || M::TriggerHistory,
        &[Identifier, Option("Before", || M::JobBefore)],
        Operation::Module(Module::Trigger),
    ),
    Command(
        "Trigger",
        "Fire",
        || M::TriggerFire,
        &[Identifier, Positional("Fire", || M::TriggerFire).Required()],
        Operation::Module(Module::Trigger),
    ),
    Command(
        "Trigger",
        "Decide",
        || M::TriggerDecide,
        &[
            Identifier,
            Positional("Fire", || M::TriggerFire).Required(),
            TriggerFile,
        ],
        Operation::Module(Module::Trigger),
    ),
    Command(
        "Candidate",
        "List",
        || M::Candidates,
        &[Session, Option("After", || M::CandidateCursor).Default("0")],
        Operation::Module(Module::Candidate),
    ),
    Command(
        "Candidate",
        "Get",
        || M::CandidateShow,
        &[Session, Attempt],
        Operation::Module(Module::Candidate),
    ),
    Command(
        "Candidate",
        "Choose",
        || M::CandidateChoose,
        &[
            Session,
            Attempt,
            Positional("Candidate", || M::CandidateId).Required(),
            CandidateDigest,
        ],
        Operation::Module(Module::Candidate),
    ),
    Command(
        "Candidate",
        "Recover",
        || M::CandidateRecover,
        &[
            Session,
            Positional("Run", || M::RunId).Required(),
            Attempt,
            CandidateDigest,
            Option("Key", || M::CandidateRecoveryKey).Required(),
        ],
        Operation::Module(Module::Candidate),
    ),
    Command(
        "Artifact",
        "Export",
        || M::ArtifactExport,
        &[
            Session,
            Positional("Id", || M::ArtifactId).Required(),
            Option("File", || M::ArtifactFile).Required(),
        ],
        Operation::Job(JobOperation::ArtifactExport),
    ),
    Command(
        "Artifact",
        "Import",
        || M::ArtifactImport,
        &[Session, Option("File", || M::ArtifactMediaFile).Required()],
        Operation::Job(JobOperation::ArtifactImport),
    ),
    Command(
        "Artifact",
        "List",
        || M::MediaAttachments,
        &[Session, Option("Before", || M::Before)],
        Operation::Job(JobOperation::MediaList),
    ),
    Command(
        "Skill",
        "List",
        || M::SkillCommands,
        &[Session],
        Operation::Catalog(CatalogOperation::SkillList),
    ),
    Command(
        "Capability",
        "List",
        || M::Composition,
        &[Session],
        Operation::Catalog(CatalogOperation::CapabilityList),
    ),
    Command(
        "Config",
        "List",
        || M::ConfigList,
        &[Kind, Flag("History", || M::ConfigHistory)],
        Operation::Catalog(CatalogOperation::ConfigList),
    ),
    Command(
        "Config",
        "Get",
        || M::ConfigGet,
        &[
            Kind,
            Identifier,
            Option("Revision", || M::Revision).Number(1),
        ],
        Operation::Catalog(CatalogOperation::ConfigGet),
    ),
    Command(
        "Config",
        "Publish",
        || M::ConfigPublish,
        &[Kind, File],
        Operation::Catalog(CatalogOperation::ConfigPublish),
    ),
    Command(
        "Config",
        "Delete",
        || M::ConfigDeleteCommand,
        &[Kind, Identifier],
        Operation::Catalog(CatalogOperation::ConfigDelete),
    ),
    Command(
        "Driver",
        "List",
        || M::Drivers,
        &[],
        Operation::Catalog(CatalogOperation::DriverList),
    ),
    Command(
        "Draft",
        "Begin",
        || M::RecipeEditorBegin,
        &[
            ModelKind,
            Identifier,
            Positional("Revision", || M::Revision).Required(),
        ],
        Operation::Module(Module::Draft),
    ),
    Command(
        "Draft",
        "Import",
        || M::RecipeEditorImport,
        &[ModelKind, File],
        Operation::Module(Module::Draft),
    ),
    Command(
        "Draft",
        "Set",
        || M::RecipeEditorSet,
        &[
            Pointer,
            Positional("JsonValue", || M::RecipeEditorJson).Required(),
        ],
        Operation::Module(Module::Draft),
    ),
    Command(
        "Draft",
        "Remove",
        || M::RecipeEditorRemove,
        &[Pointer],
        Operation::Module(Module::Draft),
    ),
    Command(
        "Draft",
        "Pin",
        || M::RecipeEditorPin,
        &[Positional("Revision", || M::Revision).Required()],
        Operation::Module(Module::Draft),
    ),
    Command(
        "Draft",
        "Export",
        || M::RecipeEditorExport,
        &[File],
        Operation::Module(Module::Draft),
    ),
    Command(
        "Draft",
        "Get",
        || M::RecipeEditorShow,
        &[],
        Operation::Module(Module::Draft),
    ),
    Command(
        "Draft",
        "Catalog",
        || M::RecipeEditorCatalog,
        &[],
        Operation::Module(Module::Draft),
    ),
    Command(
        "Draft",
        "Validate",
        || M::RecipeEditorValidate,
        &[],
        Operation::Module(Module::Draft),
    ),
    Command(
        "Draft",
        "Publish",
        || M::RecipeEditorPublish,
        &[],
        Operation::Module(Module::Draft),
    ),
    Command(
        "Draft",
        "Retry",
        || M::RecipeEditorRetry,
        &[],
        Operation::Module(Module::Draft),
    ),
    Command(
        "Draft",
        "Discard",
        || M::RecipeEditorDiscard,
        &[],
        Operation::Module(Module::Draft),
    ),
    Command(
        "Gateway",
        "Roster",
        || M::GatewayRoster,
        &[GatewayId, GatewayRevision, GatewayLimit, After],
        Operation::Module(Module::Gateway),
    ),
    Command(
        "Credential",
        "Get",
        || M::GatewayCredential,
        &[Reference],
        Operation::Module(Module::Credential),
    ),
    Command(
        "Credential",
        "Set",
        || M::GatewaySecretSet,
        &[
            Reference,
            Option("Expected", || M::Expected).Required(),
            Option("Operation", || M::GatewayOperation).Required(),
            Option("File", || M::GatewayKeyFile),
            Flag("Stdin", || M::GatewaySecretPrompt).Conflicts(&["File"]),
        ],
        Operation::Module(Module::Credential),
    ),
    Command(
        "Gateway",
        "Usage",
        || M::GatewayUsage,
        &[
            Option("From", || M::GatewayFrom).Required(),
            Option("Until", || M::GatewayUntil).Required(),
            Option("Instance", || M::Instance),
            Option("Call", || M::GatewayUsageCall),
            Option("State", || M::GatewayUsageState).Choice(UsageStates),
            Option("Consumer", || M::GatewayConsumers),
            GatewayLimit,
            After,
        ],
        Operation::Module(Module::Gateway),
    ),
    Command(
        "Gateway",
        "Status",
        || M::GatewayStatus,
        &[GatewayId, GatewayRevision],
        Operation::Module(Module::Gateway),
    ),
    Command(
        "Gateway",
        "Health",
        || M::GatewayHealth,
        &[GatewayId, GatewayRevision],
        Operation::Module(Module::Gateway),
    ),
    Command(
        "Gateway",
        "Probe",
        || M::GatewayTestConnection,
        &[GatewayId, GatewayRevision],
        Operation::Module(Module::Gateway),
    ),
    Command(
        "Hook",
        "List",
        || M::HookList,
        &[],
        Operation::Module(Module::Hook),
    ),
    Command(
        "Mcp",
        "List",
        || M::McpList,
        &[],
        Operation::Module(Module::Mcp),
    ),
    Command(
        "Mcp",
        "Probe",
        || M::McpProbe,
        &[Positional("Id", || M::Instance).Required()],
        Operation::Module(Module::Mcp),
    ),
    Command(
        "Mcp",
        "Serve",
        || M::McpServe,
        &[Positional("Recipe", || M::Recipe).Required(), Workspace],
        Operation::Module(Module::Mcp),
    ),
    Command(
        "Mcp",
        "Setup",
        || M::IdentitySetup,
        &[
            Option("Issuer", || M::IdentityIssuer).Required(),
            Option("ClientId", || M::IdentityClientId).Required(),
            Option("File", || M::IdentityFile).Required(),
            Option("PasswordFile", || M::IdentityPasswordFile),
            Option("Port", || M::IdentityPort).Number(1),
        ],
        Operation::Identity(IdentityOperation::Setup),
    ),
    Command(
        "Mcp",
        "Login",
        || M::IdentityLogin,
        &[],
        Operation::Identity(IdentityOperation::Login),
    ),
    Command(
        "Mcp",
        "Show",
        || M::IdentityShow,
        &[],
        Operation::Identity(IdentityOperation::Show),
    ),
    Command(
        "Mcp",
        "Clear",
        || M::IdentityClear,
        &[],
        Operation::Identity(IdentityOperation::Clear),
    ),
    Command(
        "Research",
        "Providers",
        || M::ResearchProviders,
        &[],
        Operation::Module(Module::Research),
    ),
    Command(
        "Research",
        "Session",
        || M::ResearchSession,
        &[Session],
        Operation::Module(Module::Research),
    ),
    Command(
        "Research",
        "Inspect",
        || M::ResearchInspect,
        &[Session, Evidence],
        Operation::Module(Module::Research),
    ),
    Command(
        "Config",
        "Pending",
        || M::ConfigCheck,
        &[],
        Operation::Catalog(CatalogOperation::ConfigPublication),
    ),
    Command(
        "Config",
        "Retry",
        || M::ConfigRetry,
        &[],
        Operation::Catalog(CatalogOperation::ConfigPublication),
    ),
    Command(
        "Research",
        "Collect",
        || M::ResearchCollect,
        &[
            Positional("Session", || M::SessionId).Unless("File"),
            Positional("Evidence", || M::ResearchEvidence).Unless("File"),
            Positional("Archive", || M::SourceMemoryArchives).Unless("File"),
            ResearchRevision,
            Option("File", || M::ResearchCollectFile)
                .Conflicts(&["Session", "Evidence", "Archive"]),
        ],
        Operation::Module(Module::Research),
    ),
    Command(
        "Research",
        "Retry",
        || M::RetrySubmission,
        &[Session],
        Operation::Module(Module::Research),
    ),
    Command(
        "Research",
        "Pending",
        || M::PendingSubmission,
        &[Session],
        Operation::Module(Module::Research),
    ),
    Command(
        "Memory",
        "Archives",
        || M::SourceMemoryArchives,
        &[],
        Operation::Module(Module::Memory),
    ),
    Command(
        "Memory",
        "Sources",
        || M::SourceMemorySources,
        &[Archive, ArchiveRevision, Workspace, After, PageLimit],
        Operation::Module(Module::Memory),
    ),
    Command(
        "Memory",
        "Status",
        || M::SourceMemoryStatus,
        &[Archive, ArchiveRevision, Workspace],
        Operation::Module(Module::Memory),
    ),
    Command(
        "Memory",
        "Read",
        || M::SourceMemoryRead,
        &[Archive, ArchiveRevision, Workspace, Source],
        Operation::Module(Module::Memory),
    ),
    Command(
        "Memory",
        "Import",
        || M::SourceMemoryImport,
        &[
            Archive,
            ArchiveRevision,
            Workspace,
            Source,
            File,
            Option("Expected", || M::Revision).Default("0"),
            Option("Key", || M::Key).Required(),
        ],
        Operation::Module(Module::Memory),
    ),
    Command(
        "Memory",
        "Delete",
        || M::SourceMemoryDelete,
        &[
            Archive,
            ArchiveRevision,
            Workspace,
            Source,
            Option("Expected", || M::Revision).Required(),
            Option("Key", || M::Key).Required(),
        ],
        Operation::Module(Module::Memory),
    ),
    Command(
        "Memory",
        "Search",
        || M::SourceMemorySearch,
        &[
            Archive,
            ArchiveRevision,
            Workspace,
            Option("Query", || M::SourceMemoryQuery).Required(),
            Option("PlanFile", || M::SourceMemoryPlan),
            Key,
        ],
        Operation::Module(Module::Memory),
    ),
    Command(
        "Memory",
        "Page",
        || M::SourceMemoryNext,
        &[
            Archive,
            ArchiveRevision,
            Workspace,
            Option("QueryId", || M::SourceMemoryQuery).Required(),
            Option("Offset", || M::After).Default("0"),
            PageLimit,
        ],
        Operation::Module(Module::Memory),
    ),
    Command(
        "Memory",
        "Rebuild",
        || M::SourceMemoryRebuild,
        &[Archive, ArchiveRevision, Workspace, File],
        Operation::Module(Module::Memory),
    ),
    Command(
        "Memory",
        "Inspect",
        || M::SourceMemoryInspect,
        &[Archive, ArchiveRevision, Workspace],
        Operation::Module(Module::Memory),
    ),
    Command(
        "Memory",
        "Cleanup",
        || M::SourceMemoryCleanup,
        &[Archive, ArchiveRevision, Workspace],
        Operation::Module(Module::Memory),
    ),
    Command(
        "Memory",
        "Call",
        || M::SourceMemoryCall,
        &[
            Parameter {
                Accepts: Accepts::MemoryOperation,
                ..Positional("Operation", || M::SourceMemoryOperation).Required()
            },
            File,
        ],
        Operation::Module(Module::Memory),
    ),
    Command(
        "Memory",
        "Relay",
        || M::SourceMemoryRelay,
        &[
            Archive,
            ArchiveRevision,
            Workspace,
            Option("FromServer", || M::SourceMemoryFromServer).Required(),
            Option("FromTokenFile", || M::SourceMemoryFromToken).Required(),
            Option("FromArchive", || M::SourceMemoryFromArchive).Required(),
            Option("FromRevision", || M::Revision).Default("1"),
            Option("FromWorkspace", || M::SourceMemoryFromWorkspace).Required(),
            Option("Grant", || M::SourceMemoryGrant).Required(),
            Option("Key", || M::Key).Required(),
            Option("RunFile", || M::SourceMemoryRunFile),
            Detach,
        ],
        Operation::Module(Module::Memory),
    ),
    Command(
        "Session",
        "Open",
        || M::Tui,
        &[SelectedSession, Option("Keys", || M::TuiKeys)],
        Operation::Session(SessionOperation::TerminalOpen),
    ),
    Command(
        "Phone",
        "List",
        || M::PhoneNoun,
        &[],
        Operation::Device(DeviceOperation::PhoneList),
    ),
    Command(
        "Phone",
        "Get",
        || M::HandoffId,
        &[Positional("PhoneId", || M::HandoffId).Required()],
        Operation::Device(DeviceOperation::PhoneGet),
    ),
    Command(
        "Phone",
        "Claim",
        || M::PhoneClaim,
        &[
            Positional("Token", || M::PhoneToken).Required(),
            Positional("RequestId", || M::PhoneRequest).Required(),
        ],
        Operation::Device(DeviceOperation::PhoneClaim),
    ),
    Command(
        "Phone",
        "Rebind",
        || M::PhoneRebind,
        &[
            Positional("PhoneId", || M::HandoffId).Required(),
            Positional("Revision", || M::PhoneRevision).Required(),
            Positional("Token", || M::PhoneToken).Required(),
            Positional("RequestId", || M::PhoneRequest).Required(),
        ],
        Operation::Device(DeviceOperation::PhoneRebind),
    ),
    Command(
        "Phone",
        "Retire",
        || M::PhoneRetire,
        &[
            Positional("PhoneId", || M::HandoffId).Required(),
            Positional("Revision", || M::PhoneRevision).Required(),
            Positional("RequestId", || M::PhoneRequest).Required(),
        ],
        Operation::Device(DeviceOperation::PhoneRetire),
    ),
    Command(
        "Phone",
        "Control",
        || M::HandoffTitle,
        &[
            Positional("PhoneId", || M::HandoffId).Required(),
            Positional("Operation", || M::HandoffAction).Required(),
            Positional("Version", || M::HandoffVersion),
        ],
        Operation::Device(DeviceOperation::PhoneControl),
    ),
    Command(
        "Device",
        "Connect",
        || M::DeviceConnect,
        &[
            Flag("Background", || M::DeviceConnectBackground),
            Option("FromEndpoint", || M::DeviceFromEndpoint)
                .Requires(&["Endpoint", "TrustFile"])
                .Conflicts(&["Background"]),
            Flag("Sandbox", || M::DeviceConnectSandbox)
                .Requires(&["Endpoint", "TrustFile"])
                .Conflicts(&["Background", "FromEndpoint"]),
            Option("TrustFile", || M::DeviceTrustFile).Needs(&["FromEndpoint", "Sandbox"]),
            Option("Endpoint", || M::DeviceEndpoint),
        ],
        Operation::Device(DeviceOperation::Connect),
    ),
    Command(
        "Device",
        "Background",
        || M::DeviceBackground,
        &[
            Positional("State", || M::DeviceStartupState)
                .Required()
                .Choice(&["On", "Off"]),
            Option("Endpoint", || M::DeviceEndpoint),
        ],
        Operation::Device(DeviceOperation::Background),
    ),
    Command(
        "Device",
        "Startup",
        || M::DeviceStartup,
        &[
            Positional("State", || M::DeviceStartupState)
                .Required()
                .Choice(&["On", "Off"]),
            Option("Endpoint", || M::DeviceEndpoint),
        ],
        Operation::Device(DeviceOperation::Startup),
    ),
    Command(
        "Device",
        "Connections",
        || M::DeviceConnections,
        &[],
        Operation::Device(DeviceOperation::Connections),
    ),
    Command(
        "Device",
        "List",
        || M::DeviceList,
        &[],
        Operation::Device(DeviceOperation::List),
    ),
    Command(
        "Sandbox",
        "List",
        || M::DeviceSandboxes,
        &[],
        Operation::Device(DeviceOperation::Sandboxes),
    ),
    Command(
        "Sandbox",
        "Manage",
        || M::SandboxControlHelp,
        &[
            Positional("Action", || M::SandboxVerb).Required(),
            Positional("Sandbox", || M::SandboxTarget),
            Option("Generation", || M::SandboxExpected),
            Option("Operation", || M::SandboxOperationId),
            Option("Recipe", || M::SandboxRecipe),
        ],
        Operation::Device(DeviceOperation::Sandbox),
    ),
    Command(
        "Device",
        "Rename",
        || M::DeviceRename,
        &[Positional("Name", || M::DeviceNewName).Required()],
        Operation::Device(DeviceOperation::Rename),
    ),
    Command(
        "Device",
        "IssuePairing",
        || M::DeviceIssuePairing,
        &[
            Option("File", || M::DevicePairingOutputFile).Required(),
            Option("Rejoin", || M::DeviceRejoinId),
        ],
        Operation::Device(DeviceOperation::IssuePairing),
    ),
    Command(
        "Device",
        "RevokePairing",
        || M::DeviceRevokePairing,
        &[Positional("PairingId", || M::DevicePairingId).Required()],
        Operation::Device(DeviceOperation::RevokePairing),
    ),
    Command(
        "Device",
        "Verify",
        || M::DeviceVerify,
        &[
            Option("Endpoint", || M::DeviceEndpoint).Required(),
            Option("TrustFile", || M::DeviceTrustFile).Required(),
        ],
        Operation::Device(DeviceOperation::Verify),
    ),
    Command(
        "Device",
        "Join",
        || M::DeviceJoin,
        &[
            Flag("New", || M::DeviceJoinNew).Conflicts(&["Endpoint"]),
            Option("Endpoint", || M::DeviceEndpoint).Requires(&["TrustFile"]),
            Option("TrustFile", || M::DeviceTrustFile).Requires(&["Endpoint"]),
            Option("PairingFile", || M::DevicePairingFile).Requires(&["Endpoint"]),
            Option("FromServer", || M::DeviceFromServer).Requires(&["Endpoint"]),
        ],
        Operation::Device(DeviceOperation::Join),
    ),
    Command(
        "Device",
        "Forget",
        || M::DeviceForget,
        &[Positional("Device", || M::DeviceReference).Required()],
        Operation::Device(DeviceOperation::Forget),
    ),
    Command(
        "Device",
        "Revoke",
        || M::DeviceRevoke,
        &[Positional("Device", || M::DeviceReference).Required()],
        Operation::Device(DeviceOperation::Revoke),
    ),
    Command(
        "Phone",
        "Add",
        || M::DeviceAddPhone,
        &[Positional("Path", || M::DevicePhoneFile).Required()],
        Operation::Device(DeviceOperation::AddPhone),
    ),
    Command(
        "Phone",
        "Remove",
        || M::DeviceRemovePhone,
        &[Positional("Name", || M::DevicePhoneName).Required()],
        Operation::Device(DeviceOperation::RemovePhone),
    ),
    Command(
        "Phone",
        "Review",
        || M::PhoneReviewPending,
        &[Positional("Name", || M::DevicePhoneName).Required()],
        Operation::Device(DeviceOperation::PhoneReview),
    ),
    Command(
        "Phone",
        "Reconcile",
        || M::PhoneReconcile,
        &[
            Positional("Name", || M::DevicePhoneName).Required(),
            Positional("CallId", || M::PhonePendingId).Required(),
            Positional("Outcome", || M::PhoneDecision)
                .Required()
                .Choice(&["Applied", "NotApplied"]),
        ],
        Operation::Device(DeviceOperation::PhoneReconcile),
    ),
    Command(
        "Phone",
        "Serve",
        || M::PhoneServe,
        &[
            Positional("Node", || M::PhoneNodeId).Required(),
            Positional("Socket", || M::PhoneSocket).Required(),
        ],
        Operation::Device(DeviceOperation::PhoneServe),
    ),
    Command(
        "Phone",
        "Pause",
        || M::DevicePausePhone,
        &[Positional("Name", || M::DevicePhoneName).Required()],
        Operation::Device(DeviceOperation::PausePhone),
    ),
    Command(
        "Phone",
        "Takeover",
        || M::DeviceTakeoverPhone,
        &[Positional("Name", || M::DevicePhoneName).Required()],
        Operation::Device(DeviceOperation::TakeoverPhone),
    ),
    Command(
        "Phone",
        "Return",
        || M::DeviceReturnPhone,
        &[Positional("Name", || M::DevicePhoneName).Required()],
        Operation::Device(DeviceOperation::ReturnPhone),
    ),
    Command(
        "Device",
        "AddProgram",
        || M::DeviceAddProgram,
        &[
            Positional("Name", || M::DeviceProgramName).Required(),
            Positional("Path", || M::DeviceProgramPath).Required(),
        ],
        Operation::Device(DeviceOperation::AddProgram),
    ),
    Command(
        "Device",
        "RemoveProgram",
        || M::DeviceRemoveProgram,
        &[Positional("Name", || M::DeviceProgramName).Required()],
        Operation::Device(DeviceOperation::RemoveProgram),
    ),
    Command(
        "Device",
        "Mount",
        || M::DeviceMount,
        &[
            Positional("Path", || M::DeviceMountPath),
            Flag("ReadOnly", || M::DeviceMountReadOnly),
            Option("Name", || M::DeviceMountName),
        ],
        Operation::Device(DeviceOperation::Mount),
    ),
    Command(
        "Device",
        "Unmount",
        || M::DeviceUnmount,
        &[Positional("Path", || M::DeviceMountPath)],
        Operation::Device(DeviceOperation::Unmount),
    ),
    Command(
        "Device",
        "Mounts",
        || M::DeviceMounts,
        &[],
        Operation::Device(DeviceOperation::Mounts),
    ),
    Command(
        "Device",
        "Programs",
        || M::DevicePrograms,
        &[],
        Operation::Device(DeviceOperation::Programs),
    ),
    Command(
        "Device",
        "TransferPort",
        || M::DeviceTransferPort,
        &[Positional("Port", || M::DeviceTransferPortValue)],
        Operation::Device(DeviceOperation::TransferPort),
    ),
    Command(
        "Device",
        "InputModules",
        || M::DeviceInputModules,
        &[],
        Operation::Device(DeviceOperation::InputModules),
    ),
    Command(
        "Device",
        "SetInputModule",
        || M::DeviceSetInputModule,
        &[
            Positional("Port", || M::DeviceInputModulePort).Required(),
            Option("Baud", || M::DeviceInputModuleBaud).Choice(&["9600", "115200"]),
            Option("UsbId", || M::DeviceInputModuleUsbId),
            Option("Manufacturer", || M::DeviceInputModuleText),
            Option("Product", || M::DeviceInputModuleText),
            Option("Serial", || M::DeviceInputModuleText),
        ],
        Operation::Device(DeviceOperation::SetInputModule),
    ),
    Command(
        "Device",
        "AddAddress",
        || M::DeviceAddAddress,
        &[Positional("Address", || M::DeviceAddressValue).Required()],
        Operation::Device(DeviceOperation::AddAddress),
    ),
    Command(
        "Device",
        "RemoveAddress",
        || M::DeviceRemoveAddress,
        &[Positional("Address", || M::DeviceAddressValue).Required()],
        Operation::Device(DeviceOperation::RemoveAddress),
    ),
    Command(
        "Device",
        "Addresses",
        || M::DeviceAddresses,
        &[],
        Operation::Device(DeviceOperation::Addresses),
    ),
    Command(
        "Device",
        "Transfers",
        || M::DeviceTransfers,
        &[],
        Operation::Device(DeviceOperation::Transfers),
    ),
    Command(
        "Device",
        "ShellAccess",
        || M::DeviceShellAccess,
        &[Positional("State", || M::DeviceStartupState)
            .Required()
            .Choice(&["On", "Off"])],
        Operation::Device(DeviceOperation::ShellAccess),
    ),
    Command(
        "Device",
        "Shell",
        || M::DeviceShell,
        &[
            Positional("Device", || M::DeviceShellDevice),
            Option("Cwd", || M::DeviceShellCwd),
            Option("Program", || M::DeviceShellProgram),
            Option("Attach", || M::DeviceShellAttach),
        ],
        Operation::Device(DeviceOperation::Shell),
    ),
    Command(
        "Device",
        "Shells",
        || M::DeviceShells,
        &[Positional("Device", || M::DeviceShellDevice)],
        Operation::Device(DeviceOperation::Shells),
    ),
    Command(
        "Client",
        "Check",
        || M::ClientCheck,
        &[],
        Operation::Client(ClientOperation::Check),
    ),
    Command(
        "Client",
        "Failures",
        || M::ClientFailures,
        &[],
        Operation::Client(ClientOperation::Failures),
    ),
    Command(
        "Client",
        "Completion",
        || M::ClientCompletion,
        &[Positional("Shell", || M::ClientShell)
            .Required()
            .Choice(&super::Completion::Shells)],
        Operation::Client(ClientOperation::Completion),
    ),
    Command(
        "Client",
        "Stats",
        || M::StatisticsCommand,
        &[Option("Days", || M::StatisticsPeriod)
            .Number(1)
            .Default("30")],
        Operation::Client(ClientOperation::Statistics),
    ),
    Command(
        "Client",
        "Review",
        || M::ReviewCommand,
        &[Option("Year", || M::ReviewYear).Number(1970)],
        Operation::Client(ClientOperation::Review),
    ),
    Command(
        "Client",
        "ReleaseNotes",
        || M::ReleaseNotes,
        &[],
        Operation::Client(ClientOperation::ReleaseNotes),
    ),
    Command(
        "Client",
        "Update",
        || M::UpdateCommand,
        &[
            Flag("Check", || M::UpdateCheck).Conflicts(&["Automatic"]),
            Option("Automatic", || M::UpdateAutomatic).Choice(&["On", "Off"]),
        ],
        Operation::Client(ClientOperation::Update),
    ),
    Command(
        "Language",
        "Set",
        || M::SaveLanguage,
        &[Positional("Language", || M::Language)
            .Required()
            .Name(&crate::Registry::Languages)],
        Operation::LanguageSet,
    ),
    Command(
        "Location",
        "Set",
        || M::SaveLocation,
        &[
            Positional("Latitude", || M::Latitude)
                .Required()
                .Degrees(crate::Sky::LatitudeLimit),
            Positional("Longitude", || M::Longitude)
                .Required()
                .Degrees(crate::Sky::LongitudeLimit),
        ],
        Operation::LocationSet,
    ),
    Command(
        "Stage",
        "List",
        || M::ListStage,
        &[],
        Operation::Stage(StageOperation::List),
    ),
    Command(
        "Stage",
        "Show",
        || M::ShowStage,
        &[StageElement],
        Operation::Stage(StageOperation::Show),
    ),
    Command(
        "Stage",
        "Enable",
        || M::EnableStage,
        &[StageElement.Required()],
        Operation::Stage(StageOperation::Enable),
    ),
    Command(
        "Stage",
        "Disable",
        || M::DisableStage,
        &[StageElement.Required()],
        Operation::Stage(StageOperation::Disable),
    ),
    Command(
        "Stage",
        "Configure",
        || M::ConfigureStage,
        &[
            Option("MaxObjects", || M::StageMaxObjects).Number(0),
            Option("EmptyPercent", || M::StageEmptyPercent).Number(0),
        ],
        Operation::Stage(StageOperation::Configure),
    ),
];

/// The command a noun and verb name.
pub fn Find(Noun: &str, Verb: &str) -> Option<&'static CommandSpec> {
    Commands
        .iter()
        .find(|Command| Command.Noun == Noun && Command.Verb == Verb)
}

#[cfg(test)]
mod Tests {
    use super::*;
    use crate::Locale;
    #[test]
    fn EveryCommandBelongsToADeclaredNounAndIsNamedOnce() {
        for (Index, Command) in Commands.iter().enumerate() {
            assert!(
                NounTable.iter().any(|Noun| Noun.Name == Command.Noun),
                "{} {}",
                Command.Noun,
                Command.Verb
            );
            assert!(
                !Commands[..Index]
                    .iter()
                    .any(|Other| Other.Noun == Command.Noun && Other.Verb == Command.Verb),
                "{} {}",
                Command.Noun,
                Command.Verb
            );
            for Word in [Command.Noun, Command.Verb]
                .into_iter()
                .chain(Command.Parameters.iter().map(|Parameter| Parameter.Name))
            {
                assert!(
                    Word.starts_with(|First: char| First.is_ascii_uppercase())
                        && Word.chars().all(|Letter| Letter.is_ascii_alphanumeric()),
                    "{Word} is not PascalCase"
                );
            }
        }
        for Noun in NounTable {
            assert!(Commands.iter().any(|Command| Command.Noun == Noun.Name));
        }
    }
    #[test]
    fn EveryLabelHasTextInEveryLanguage() {
        for Language in ["en", "zh-Hans", "la"] {
            let Locale = Locale::New(Language);
            for Noun in NounTable {
                assert!(!Locale.T((Noun.Label)()).is_empty());
            }
            for Command in Commands {
                assert!(!Locale.T((Command.Label)()).is_empty());
                for Parameter in Command.Parameters {
                    assert!(!Locale.T((Parameter.Label)()).is_empty());
                }
            }
        }
    }
}
