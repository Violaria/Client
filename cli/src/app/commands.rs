//! The command grammar: `armillary <noun> <verb> [arguments]`. This table is
//! the single description of every command; the argument parser, the help
//! output and the dispatcher are all derived from it.
use crate::messages::Message as M;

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
    Choice(&'static [&'static str]),
    /// A memory operation path declared by the Protocol.
    MemoryOperation,
    /// A signed decimal number of degrees within this limit on either side.
    Degrees(f64),
}
#[derive(Clone, Copy)]
pub struct Parameter {
    pub name: &'static str,
    pub form: Form,
    pub label: Label,
    pub required: bool,
    pub default: Option<&'static str>,
    pub accepts: Accepts,
    pub conflicts: &'static [&'static str],
    pub requires: &'static [&'static str],
    /// The parameter is required unless this one is present.
    pub unless: Option<&'static str>,
}
const fn parameter(name: &'static str, form: Form, label: Label) -> Parameter {
    Parameter {
        name,
        form,
        label,
        required: false,
        default: None,
        accepts: Accepts::Text,
        conflicts: &[],
        requires: &[],
        unless: None,
    }
}
const fn positional(name: &'static str, label: Label) -> Parameter {
    parameter(name, Form::Positional, label)
}
const fn option(name: &'static str, label: Label) -> Parameter {
    parameter(name, Form::Option, label)
}
const fn flag(name: &'static str, label: Label) -> Parameter {
    parameter(name, Form::Flag, label)
}
const fn repeated(name: &'static str, label: Label) -> Parameter {
    parameter(name, Form::Repeated, label)
}
impl Parameter {
    const fn required(mut self) -> Self {
        self.required = true;
        self
    }
    const fn default(mut self, value: &'static str) -> Self {
        self.default = Some(value);
        self
    }
    const fn number(mut self, least: u64) -> Self {
        self.accepts = Accepts::Number(least);
        self
    }
    const fn degrees(mut self, limit: f64) -> Self {
        self.accepts = Accepts::Degrees(limit);
        self
    }
    const fn choice(mut self, values: &'static [&'static str]) -> Self {
        self.accepts = Accepts::Choice(values);
        self
    }
    const fn conflicts(mut self, names: &'static [&'static str]) -> Self {
        self.conflicts = names;
        self
    }
    const fn requires(mut self, names: &'static [&'static str]) -> Self {
        self.requires = names;
        self
    }
    const fn unless(mut self, name: &'static str) -> Self {
        self.unless = Some(name);
        self
    }
}

/// What the dispatcher runs for a command. Each group is the complete set
/// of operations one dispatch step accepts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Operation {
    ProjectOpen,
    /// The tools of the project as an MCP server; no Host is contacted.
    ProjectServe,
    /// What the model is told before a project conversation; no Host is contacted.
    ProjectSystem,
    /// A project conversation on another computer.
    ProjectSsh,
    /// The plugins of project conversations; no Host is contacted.
    Plugin(PluginOperation),
    /// The task list of the project in the current directory; no Host is contacted.
    Task(TaskOperation),
    AutoMode(AutoModeOperation),
    /// The enterprise identity for MCP servers; no Host is contacted.
    Identity(IdentityOperation),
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
/// The rules by which a model approves actions in the operator's place.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AutoModeOperation {
    Defaults,
    Config,
    /// Asks a model of the Host.
    Critique,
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
    pub const ORDER: [Self; 7] = [
        Self::Conversation,
        Self::SessionWork,
        Self::Models,
        Self::Configuration,
        Self::MemoryResearch,
        Self::Access,
        Self::Client,
    ];
    pub fn label(self) -> M<'static> {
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
    pub name: &'static str,
    pub label: Label,
    pub group: Group,
}
pub struct CommandSpec {
    pub noun: &'static str,
    pub verb: &'static str,
    pub label: Label,
    pub parameters: &'static [Parameter],
    pub operation: Operation,
}
const fn command(
    noun: &'static str,
    verb: &'static str,
    label: Label,
    parameters: &'static [Parameter],
    operation: Operation,
) -> CommandSpec {
    CommandSpec {
        noun,
        verb,
        label,
        parameters,
        operation,
    }
}

pub const NOUNS: &[Noun] = &[
    Noun {
        name: "project",
        label: || M::ProjectOpen,
        group: Group::Conversation,
    },
    Noun {
        name: "plugin",
        label: || M::PluginList,
        group: Group::Conversation,
    },
    Noun {
        name: "task",
        label: || M::TaskList,
        group: Group::Conversation,
    },
    Noun {
        name: "autoMode",
        label: || M::AutoModeRules,
        group: Group::Configuration,
    },
    Noun {
        name: "session",
        label: || M::Sessions,
        group: Group::Conversation,
    },
    Noun {
        name: "run",
        label: || M::CommandRun,
        group: Group::Conversation,
    },
    Noun {
        name: "approval",
        label: || M::CommandApproval,
        group: Group::Conversation,
    },
    Noun {
        name: "permission",
        label: || M::PermissionRuleTitle,
        group: Group::Conversation,
    },
    Noun {
        name: "input",
        label: || M::Inputs,
        group: Group::Conversation,
    },
    Noun {
        name: "attention",
        label: || M::CommandAttention,
        group: Group::Conversation,
    },
    Noun {
        name: "job",
        label: || M::Jobs,
        group: Group::SessionWork,
    },
    Noun {
        name: "workflow",
        label: || M::CommandWorkflow,
        group: Group::SessionWork,
    },
    Noun {
        name: "agent",
        label: || M::Agents,
        group: Group::SessionWork,
    },
    Noun {
        name: "cron",
        label: || M::Crons,
        group: Group::SessionWork,
    },
    Noun {
        name: "candidate",
        label: || M::Candidates,
        group: Group::SessionWork,
    },
    Noun {
        name: "artifact",
        label: || M::CommandArtifact,
        group: Group::SessionWork,
    },
    Noun {
        name: "worktree",
        label: || M::Worktrees,
        group: Group::SessionWork,
    },
    Noun {
        name: "skill",
        label: || M::SkillCommands,
        group: Group::SessionWork,
    },
    Noun {
        name: "capability",
        label: || M::Composition,
        group: Group::SessionWork,
    },
    Noun {
        name: "recipe",
        label: || M::CommandRecipe,
        group: Group::Models,
    },
    Noun {
        name: "model",
        label: || M::CallModels,
        group: Group::Models,
    },
    Noun {
        name: "call",
        label: || M::CommandCall,
        group: Group::Models,
    },
    Noun {
        name: "config",
        label: || M::CommandConfig,
        group: Group::Configuration,
    },
    Noun {
        name: "draft",
        label: || M::RecipeEditorTitle,
        group: Group::Configuration,
    },
    Noun {
        name: "driver",
        label: || M::Drivers,
        group: Group::Configuration,
    },
    Noun {
        name: "gateway",
        label: || M::GatewayHelp,
        group: Group::Configuration,
    },
    Noun {
        name: "credential",
        label: || M::CommandCredential,
        group: Group::Configuration,
    },
    Noun {
        name: "mcp",
        label: || M::McpHelp,
        group: Group::Configuration,
    },
    Noun {
        name: "hook",
        label: || M::HookHelp,
        group: Group::Configuration,
    },
    Noun {
        name: "trigger",
        label: || M::Triggers,
        group: Group::Configuration,
    },
    Noun {
        name: "memory",
        label: || M::SourceMemoryTitle,
        group: Group::MemoryResearch,
    },
    Noun {
        name: "research",
        label: || M::ResearchHelp,
        group: Group::MemoryResearch,
    },
    Noun {
        name: "auth",
        label: || M::CommandAuth,
        group: Group::Access,
    },
    Noun {
        name: "principal",
        label: || M::CommandPrincipal,
        group: Group::Access,
    },
    Noun {
        name: "key",
        label: || M::CommandKey,
        group: Group::Access,
    },
    Noun {
        name: "client",
        label: || M::ClientNoun,
        group: Group::Client,
    },
    Noun {
        name: "language",
        label: || M::CommandLanguage,
        group: Group::Client,
    },
    Noun {
        name: "location",
        label: || M::CommandLocation,
        group: Group::Client,
    },
    Noun {
        name: "stage",
        label: || M::CommandStage,
        group: Group::Client,
    },
];

const DECISIONS: &[&str] = &["approve", "deny"];
const RULE_SCOPES: &[&str] = &["session", "workspace"];
const RUN_OUTCOMES: &[&str] = &["unknown", "applied", "notApplied"];
const SESSION: Parameter = positional("session", || M::SessionId).required();
const STAGE_ELEMENT: Parameter =
    positional("element", || M::StageElement).choice(&crate::sky::stage::Element::NAMES);
const SELECTED_SESSION: Parameter = positional("session", || M::SessionId);
const JOB: Parameter = positional("id", || M::JobId).required();
const KEY: Parameter = option("key", || M::Key);
const IDEMPOTENCY_KEY: Parameter = option("key", || M::IdempotencyKey);
const AFTER: Parameter = option("after", || M::After);
const CURSOR: Parameter = option("after", || M::After).number(0);
const ATTEMPT_OF: Parameter = option("attemptOf", || M::AttemptOf);
const DETACH: Parameter = flag("detach", || M::Detach);
const WORKTREE_NAME: Parameter = option("worktree", || M::WorktreeName);
const REVISION: Parameter = option("revision", || M::Revision);
const FILE: Parameter = option("file", || M::File).required();
const KIND: Parameter = positional("kind", || M::Kind)
    .required()
    .choice(&crate::registry::ALL_CONFIGURATION_KIND_NAMES);
const IDENTIFIER: Parameter = positional("id", || M::Identifier).required();

const AGENT: Parameter = positional("agent", || M::AgentId).required();
const EXECUTION: Parameter = positional("execution", || M::AgentExecution).required();
const CRON: Parameter = positional("id", || M::CronId).required();
const INPUT: Parameter = positional("id", || M::InputId).required();
const TRIGGER_FILE: Parameter = option("file", || M::TriggerRequestFile).required();
const ATTEMPT: Parameter = positional("attempt", || M::CandidateAttempt).required();
const CANDIDATE_DIGEST: Parameter = option("digest", || M::CandidateDigest).required();

const GATEWAY_ID: Parameter = positional("id", || M::Instance).required();
const GATEWAY_REVISION: Parameter = option("revision", || M::Revision).default("1");
const GATEWAY_LIMIT: Parameter = option("limit", || M::GatewayList).default("50");
const REFERENCE: Parameter = positional("reference", || M::GatewayCredential).required();
const USAGE_STATES: &[&str] = &[
    "prepared",
    "dispatched",
    "streaming",
    "settled",
    "cancelled",
    "uncertain",
];

const RESEARCH_REVISION: Parameter = option("revision", || M::Revision).default("1").number(1);
const EVIDENCE: Parameter = positional("evidence", || M::ResearchEvidence).required();

const ARCHIVE: Parameter = option("archive", || M::SourceMemoryArchives).required();
const ARCHIVE_REVISION: Parameter = option("revision", || M::Revision).default("1");
const WORKSPACE: Parameter = option("workspace", || M::Workspace).required();
const SOURCE: Parameter = option("source", || M::SourceMemorySourceId).required();
const PAGE_LIMIT: Parameter = option("limit", || M::SourceMemorySources).default("100");

const PRINCIPAL: Parameter = positional("principal", || M::PrincipalId).required();
const KEY_ID: Parameter = positional("keyId", || M::KeyId).required();
const NAME: Parameter = option("name", || M::DisplayName).required();
const SCOPE: Parameter = repeated("scope", || M::AccessScope).choice(armillaryProtocol::SCOPES);
const MODELS_GRANT: Parameter = option("models", || M::AccessModels);
const RECIPES_GRANT: Parameter = option("recipes", || M::AccessRecipes);
const WORKSPACES_GRANT: Parameter = option("workspaces", || M::AccessWorkspaces);
const CONTROL: Parameter = repeated("control", || M::ControlValue);
const CALL_MODEL: Parameter = positional("model", || M::ModelId).required();
const CALL: Parameter = positional("call", || M::CallId).required();
const SEEN_CURSOR: Parameter = positional("cursor", || M::SeenCursor).required();
const CALL_MESSAGE: Parameter = positional("message", || M::Message).unless("file");
const CALL_FILE: Parameter = option("file", || M::CallRequestFile).conflicts(&["message"]);
const CALL_SYSTEM: Parameter = option("system", || M::CallSystem);
const CALL_AFTER: Parameter = option("after", || M::CallAfter);
const MAX_OUTPUT: Parameter = option("maxOutputTokens", || M::MaxOutputTokens).number(1);
const OUTPUT_SCHEMA: Parameter = option("outputSchema", || M::OutputSchemaFile);

const MODEL_KIND: Parameter = positional("kind", || M::Kind)
    .required()
    .choice(&crate::modelEditor::KIND_NAMES);
const POINTER: Parameter = positional("pointer", || M::RecipeEditorPointer).required();

const PLUGIN: Parameter = positional("plugin", || M::PluginName).required();
const CLIENT_API: Operation = Operation::Module(Module::ClientApi);

pub const COMMANDS: &[CommandSpec] = &[
    command(
        "project",
        "open",
        || M::ProjectOpen,
        &[
            option("session", || M::SessionId),
            option("model", || M::ModelId),
            option("message", || M::Message),
            flag("auto", || M::ProjectAuto),
            flag("brief", || M::ProjectBrief),
            flag("bare", || M::ProjectBare),
        ],
        Operation::ProjectOpen,
    ),
    command(
        "project",
        "serve",
        || M::ProjectServe,
        &[flag("changes", || M::ProjectServeChanges)],
        Operation::ProjectServe,
    ),
    command(
        "project",
        "system",
        || M::ProjectSystem,
        &[
            flag("brief", || M::ProjectBrief),
            flag("bare", || M::ProjectBare),
        ],
        Operation::ProjectSystem,
    ),
    command(
        "project",
        "ssh",
        || M::ProjectSsh,
        &[
            positional("host", || M::ProjectSshHost).required(),
            positional("directory", || M::ProjectSshDirectory).default("~"),
            option("model", || M::ModelId),
            flag("auto", || M::ProjectAuto),
            flag("brief", || M::ProjectBrief),
            flag("bare", || M::ProjectBare),
        ],
        Operation::ProjectSsh,
    ),
    command(
        "plugin",
        "list",
        || M::PluginList,
        &[],
        Operation::Plugin(PluginOperation::List),
    ),
    command(
        "plugin",
        "validate",
        || M::PluginValidate,
        &[positional("path", || M::PluginPath).required()],
        Operation::Plugin(PluginOperation::Validate),
    ),
    command(
        "plugin",
        "install",
        || M::PluginInstall,
        &[positional("source", || M::PluginSource).required()],
        Operation::Plugin(PluginOperation::Install),
    ),
    command(
        "plugin",
        "uninstall",
        || M::PluginUninstall,
        &[PLUGIN],
        Operation::Plugin(PluginOperation::Uninstall),
    ),
    command(
        "plugin",
        "enable",
        || M::PluginEnable,
        &[PLUGIN],
        Operation::Plugin(PluginOperation::Enable),
    ),
    command(
        "plugin",
        "disable",
        || M::PluginDisable,
        &[positional("plugin", || M::PluginName)],
        Operation::Plugin(PluginOperation::Disable),
    ),
    command(
        "plugin",
        "update",
        || M::PluginUpdate,
        &[PLUGIN],
        Operation::Plugin(PluginOperation::Update),
    ),
    command(
        "task",
        "create",
        || M::TaskCreate,
        &[
            positional("subject", || M::TaskSubject).required(),
            option("description", || M::TaskDescription),
        ],
        Operation::Task(TaskOperation::Create),
    ),
    command(
        "task",
        "list",
        || M::TaskList,
        &[],
        Operation::Task(TaskOperation::List),
    ),
    command(
        "task",
        "get",
        || M::TaskGet,
        &[positional("id", || M::TaskId).required()],
        Operation::Task(TaskOperation::Get),
    ),
    command(
        "task",
        "update",
        || M::TaskUpdate,
        &[
            positional("id", || M::TaskId).required(),
            option("subject", || M::TaskSubject),
            option("description", || M::TaskDescription),
            option("status", || M::TaskStatus).choice(&[
                "pending",
                "inProgress",
                "completed",
                "deleted",
            ]),
        ],
        Operation::Task(TaskOperation::Update),
    ),
    command(
        "task",
        "path",
        || M::TaskPath,
        &[],
        Operation::Task(TaskOperation::Path),
    ),
    command(
        "autoMode",
        "defaults",
        || M::AutoModeDefaults,
        &[],
        Operation::AutoMode(AutoModeOperation::Defaults),
    ),
    command(
        "autoMode",
        "config",
        || M::AutoModeConfig,
        &[],
        Operation::AutoMode(AutoModeOperation::Config),
    ),
    command(
        "autoMode",
        "critique",
        || M::AutoModeCritique,
        &[option("model", || M::ModelId)],
        Operation::AutoMode(AutoModeOperation::Critique),
    ),
    command("auth", "whoami", || M::AuthWhoami, &[], CLIENT_API),
    command(
        "auth",
        "login",
        || M::AuthLogin,
        &[
            option("file", || M::KeyInputFile),
            flag("stdin", || M::KeyInputStdin).conflicts(&["file"]),
        ],
        Operation::AuthLogin,
    ),
    command(
        "auth",
        "logout",
        || M::AuthLogout,
        &[],
        Operation::AuthLogout,
    ),
    command(
        "principal",
        "list",
        || M::PrincipalList,
        &[AFTER],
        CLIENT_API,
    ),
    command(
        "principal",
        "get",
        || M::PrincipalGet,
        &[PRINCIPAL],
        CLIENT_API,
    ),
    command(
        "principal",
        "create",
        || M::PrincipalCreate,
        &[
            positional("id", || M::PrincipalId).required(),
            NAME,
            SCOPE,
            MODELS_GRANT,
            RECIPES_GRANT,
            WORKSPACES_GRANT,
        ],
        CLIENT_API,
    ),
    command(
        "principal",
        "access",
        || M::PrincipalAccessSet,
        &[
            PRINCIPAL,
            SCOPE,
            MODELS_GRANT,
            RECIPES_GRANT,
            WORKSPACES_GRANT,
        ],
        CLIENT_API,
    ),
    command(
        "principal",
        "disable",
        || M::PrincipalDisable,
        &[PRINCIPAL],
        CLIENT_API,
    ),
    command(
        "principal",
        "enable",
        || M::PrincipalEnable,
        &[PRINCIPAL],
        CLIENT_API,
    ),
    command(
        "key",
        "list",
        || M::KeyList,
        &[PRINCIPAL, AFTER],
        CLIENT_API,
    ),
    command("key", "get", || M::KeyGet, &[PRINCIPAL, KEY_ID], CLIENT_API),
    command(
        "key",
        "create",
        || M::KeyCreate,
        &[
            PRINCIPAL,
            NAME,
            option("expiresAt", || M::KeyExpiresAt),
            SCOPE,
            MODELS_GRANT,
            RECIPES_GRANT,
            WORKSPACES_GRANT,
        ],
        CLIENT_API,
    ),
    command(
        "key",
        "revoke",
        || M::KeyRevoke,
        &[PRINCIPAL, KEY_ID],
        CLIENT_API,
    ),
    command("model", "list", || M::CallModels, &[AFTER], CLIENT_API),
    command("model", "get", || M::CallModel, &[CALL_MODEL], CLIENT_API),
    command(
        "call",
        "create",
        || M::CallCreate,
        &[
            CALL_MODEL,
            CALL_MESSAGE,
            CALL_FILE,
            CALL_SYSTEM,
            CONTROL,
            MAX_OUTPUT,
            CALL_AFTER,
            OUTPUT_SCHEMA,
            IDEMPOTENCY_KEY,
            DETACH,
        ],
        CLIENT_API,
    ),
    command(
        "call",
        "preview",
        || M::CallPreview,
        &[
            CALL_MODEL,
            CALL_MESSAGE,
            CALL_FILE,
            CALL_SYSTEM,
            CONTROL,
            MAX_OUTPUT,
            CALL_AFTER,
            OUTPUT_SCHEMA,
        ],
        CLIENT_API,
    ),
    command(
        "attention",
        "list",
        || M::AttentionList,
        &[AFTER],
        CLIENT_API,
    ),
    command(
        "attention",
        "watch",
        || M::AttentionWatch,
        &[CURSOR],
        CLIENT_API,
    ),
    command(
        "attention",
        "seen",
        || M::AttentionSeen,
        &[SESSION, SEEN_CURSOR],
        CLIENT_API,
    ),
    command("call", "list", || M::CallList, &[AFTER], CLIENT_API),
    command("call", "get", || M::CallGet, &[CALL], CLIENT_API),
    command("call", "watch", || M::CallWatch, &[CALL], CLIENT_API),
    command("call", "cancel", || M::CallCancel, &[CALL], CLIENT_API),
    command(
        "recipe",
        "save",
        || M::RecipeFamilySave,
        &[FILE],
        CLIENT_API,
    ),
    command("recipe", "list", || M::RecipeList, &[AFTER], CLIENT_API),
    command(
        "recipe",
        "get",
        || M::RecipeGet,
        &[positional("recipe", || M::Recipe).required()],
        CLIENT_API,
    ),
    command(
        "recipe",
        "run",
        || M::RecipeRun,
        &[
            positional("recipe", || M::Recipe).required(),
            positional("message", || M::Message).required(),
            WORKSPACE,
            option("model", || M::SessionModel),
            CONTROL,
            WORKTREE_NAME,
            IDEMPOTENCY_KEY,
            DETACH,
        ],
        CLIENT_API,
    ),
    command(
        "worktree",
        "list",
        || M::WorktreeList,
        &[option("workspace", || M::WorktreeWorkspace).required()],
        CLIENT_API,
    ),
    command(
        "worktree",
        "remove",
        || M::WorktreeRemove,
        &[
            positional("worktree", || M::WorktreeId).required(),
            flag("discard", || M::WorktreeDiscard),
        ],
        CLIENT_API,
    ),
    command(
        "session",
        "list",
        || M::Sessions,
        &[],
        Operation::Session(SessionOperation::List),
    ),
    command(
        "session",
        "create",
        || M::Create,
        &[
            option("recipe", || M::Recipe).required(),
            REVISION,
            option("workspace", || M::Workspace).required(),
            option("model", || M::SessionModel),
            CONTROL,
            WORKTREE_NAME,
        ],
        Operation::Session(SessionOperation::Create),
    ),
    command(
        "session",
        "select",
        || M::Select,
        &[SESSION],
        Operation::Session(SessionOperation::Select),
    ),
    command(
        "session",
        "get",
        || M::Show,
        &[SELECTED_SESSION],
        Operation::Session(SessionOperation::Get),
    ),
    command(
        "session",
        "tasks",
        || M::SessionTasks,
        &[SELECTED_SESSION],
        Operation::Session(SessionOperation::Tasks),
    ),
    command(
        "session",
        "history",
        || M::SessionHistory,
        &[
            SELECTED_SESSION,
            option("before", || M::HistoryBefore),
            option("text", || M::HistoryText),
        ],
        Operation::Session(SessionOperation::History),
    ),
    command(
        "session",
        "language",
        || M::WorkspaceLanguage,
        &[
            SELECTED_SESSION,
            option("path", || M::WorkspaceLanguagePath).required(),
            option("kind", || M::WorkspaceLanguageKind)
                .choice(&["hover", "definition", "documentSymbols"])
                .required(),
            option("line", || M::WorkspaceLanguageLine),
            option("character", || M::WorkspaceLanguageCharacter),
        ],
        Operation::Session(SessionOperation::Language),
    ),
    command(
        "session",
        "branch",
        || M::HistoryBranch,
        &[
            SELECTED_SESSION,
            option("through", || M::HistoryThrough).required(),
            IDEMPOTENCY_KEY,
        ],
        Operation::Session(SessionOperation::Branch),
    ),
    command(
        "session",
        "export",
        || M::ExportSession,
        &[SELECTED_SESSION, positional("file", || M::ExportFile)],
        Operation::Session(SessionOperation::Export),
    ),
    command(
        "session",
        "importHistory",
        || M::HistoryImport,
        &[SELECTED_SESSION, FILE, option("agent", || M::HistoryAgent)],
        Operation::Session(SessionOperation::ImportHistory),
    ),
    command(
        "session",
        "rename",
        || M::SessionRename,
        &[SELECTED_SESSION, option("name", || M::SessionNameOption)],
        Operation::Session(SessionOperation::Rename),
    ),
    command(
        "session",
        "tag",
        || M::SessionTag,
        &[SELECTED_SESSION, repeated("tag", || M::SessionTagOption)],
        Operation::Session(SessionOperation::Tag),
    ),
    command(
        "session",
        "move",
        || M::SessionMove,
        &[
            SELECTED_SESSION,
            option("worktree", || M::SessionMoveOption),
        ],
        Operation::Session(SessionOperation::Move),
    ),
    command(
        "session",
        "pause",
        || M::Pause,
        &[SELECTED_SESSION],
        Operation::Session(SessionOperation::Lifecycle),
    ),
    command(
        "session",
        "resume",
        || M::Resume,
        &[SELECTED_SESSION],
        Operation::Session(SessionOperation::Lifecycle),
    ),
    command(
        "session",
        "close",
        || M::Close,
        &[SELECTED_SESSION],
        Operation::Session(SessionOperation::Lifecycle),
    ),
    command(
        "session",
        "watch",
        || M::Watch,
        &[SELECTED_SESSION, AFTER, option("run", || M::FilterRun)],
        Operation::Session(SessionOperation::Watch),
    ),
    command(
        "session",
        "compact",
        || M::Compact,
        &[
            SESSION,
            option("instructions", || M::CompactInstructions),
            option("checkpoint", || M::CompactCheckpoint)
                .requires(&["sourceDigest"])
                .conflicts(&["instructions"]),
            option("sourceDigest", || M::CompactSourceDigest).requires(&["checkpoint"]),
            KEY,
            ATTEMPT_OF,
            DETACH,
        ],
        Operation::Session(SessionOperation::Compact),
    ),
    command(
        "run",
        "start",
        || M::Send,
        &[
            SESSION,
            positional("message", || M::Message).required(),
            KEY,
            ATTEMPT_OF,
            CONTROL,
            DETACH,
        ],
        Operation::Session(SessionOperation::RunStart),
    ),
    command(
        "run",
        "pending",
        || M::PendingSubmission,
        &[SELECTED_SESSION],
        Operation::Session(SessionOperation::RunPending),
    ),
    command(
        "run",
        "retry",
        || M::RetrySubmission,
        &[SESSION, DETACH],
        Operation::Session(SessionOperation::RunRetry),
    ),
    command(
        "run",
        "cancel",
        || M::Cancel,
        &[positional("run", || M::RunId).required()],
        Operation::Session(SessionOperation::RunCancel),
    ),
    command(
        "run",
        "resolve",
        || M::RunResolve,
        &[
            positional("run", || M::RunId).required(),
            positional("outcome", || M::RunResolveOutcome)
                .required()
                .choice(RUN_OUTCOMES),
            option("note", || M::JobReconcileNote),
        ],
        Operation::Session(SessionOperation::RunResolve),
    ),
    command(
        "permission",
        "list",
        || M::PermissionRuleListCommand,
        &[],
        Operation::Module(Module::Permission),
    ),
    command(
        "permission",
        "allow",
        || M::PermissionRuleAllow,
        &[
            positional("tool", || M::PermissionRuleToolName).required(),
            WORKSPACE,
            option("session", || M::SessionId),
            option("command", || M::PermissionRuleCommand),
            flag("more", || M::PermissionRuleMore),
            flag("readOnly", || M::PermissionRuleReadOnly),
            option("path", || M::PermissionRulePath),
        ],
        Operation::Module(Module::Permission),
    ),
    command(
        "permission",
        "remove",
        || M::PermissionRuleRemove,
        &[positional("rule", || M::PermissionRuleId).required()],
        Operation::Module(Module::Permission),
    ),
    command(
        "approval",
        "list",
        || M::ApprovalList,
        &[SELECTED_SESSION],
        Operation::Session(SessionOperation::ApprovalList),
    ),
    command(
        "approval",
        "decide",
        || M::Approve,
        &[
            positional("approval", || M::ApprovalId).required(),
            positional("decision", || M::Decision)
                .required()
                .choice(DECISIONS),
            option("digest", || M::PreviewDigest),
            option("remember", || M::ApprovalRemember).choice(RULE_SCOPES),
        ],
        Operation::Session(SessionOperation::ApprovalDecide),
    ),
    command(
        "input",
        "list",
        || M::Inputs,
        &[SESSION],
        Operation::Module(Module::Input),
    ),
    command(
        "input",
        "get",
        || M::Show,
        &[SESSION, INPUT],
        Operation::Module(Module::Input),
    ),
    command(
        "input",
        "withdraw",
        || M::InputWithdraw,
        &[SESSION, INPUT],
        Operation::Module(Module::Input),
    ),
    command(
        "input",
        "pending",
        || M::InputPending,
        &[SESSION],
        Operation::Module(Module::Input),
    ),
    command(
        "input",
        "retry",
        || M::InputRetry,
        &[SESSION],
        Operation::Module(Module::Input),
    ),
    command(
        "input",
        "send",
        || M::InputAdd,
        &[
            SESSION,
            positional("input", || M::Message)
                .unless("file")
                .conflicts(&["file"]),
            option("file", || M::File),
            option("priority", || M::InputPriority)
                .default("next")
                .choice(&["now", "next", "later"]),
            KEY,
        ],
        Operation::Module(Module::Input),
    ),
    command(
        "job",
        "list",
        || M::Jobs,
        &[SESSION, option("before", || M::JobBefore)],
        Operation::Job(JobOperation::List),
    ),
    command(
        "job",
        "get",
        || M::Job,
        &[SESSION, JOB],
        Operation::Job(JobOperation::Get),
    ),
    command(
        "job",
        "notice",
        || M::JobNotice,
        &[SESSION, JOB],
        Operation::Job(JobOperation::Notice),
    ),
    command(
        "job",
        "output",
        || M::JobOutput,
        &[SESSION, JOB, AFTER],
        Operation::Job(JobOperation::Output),
    ),
    command(
        "job",
        "cancel",
        || M::CancelJob,
        &[SESSION, JOB],
        Operation::Job(JobOperation::Cancel),
    ),
    command(
        "job",
        "observe",
        || M::ObserveJob,
        &[SESSION, JOB, AFTER],
        Operation::Job(JobOperation::Observe),
    ),
    command(
        "job",
        "interact",
        || M::InteractJob,
        &[
            SESSION,
            JOB,
            option("file", || M::JobInteractionFile).required(),
        ],
        Operation::Job(JobOperation::Interact),
    ),
    command(
        "job",
        "reconcile",
        || M::ReconcileJob,
        &[
            SESSION,
            JOB,
            option("file", || M::JobReconcileFile).required(),
        ],
        Operation::Job(JobOperation::Reconcile),
    ),
    command(
        "workflow",
        "nodes",
        || M::WorkflowNodes,
        &[],
        Operation::Job(JobOperation::WorkflowNodes),
    ),
    command(
        "workflow",
        "check",
        || M::WorkflowCheck,
        &[option("file", || M::WorkflowCheckFile).required()],
        Operation::Job(JobOperation::WorkflowCheck),
    ),
    command(
        "workflow",
        "start",
        || M::WorkflowStart,
        &[
            SESSION,
            option("file", || M::WorkflowStartFile).required(),
            KEY,
            DETACH,
        ],
        Operation::Session(SessionOperation::WorkflowStart),
    ),
    command(
        "workflow",
        "signal",
        || M::WorkflowSignal,
        &[
            SESSION,
            JOB,
            option("file", || M::WorkflowSignalFile).required(),
        ],
        Operation::Job(JobOperation::WorkflowSignal),
    ),
    command(
        "workflow",
        "reconcile",
        || M::WorkflowReconcile,
        &[
            SESSION,
            JOB,
            positional("sequence", || M::ActivitySequence).required(),
            option("file", || M::WorkflowReconcileFile).required(),
        ],
        Operation::Job(JobOperation::WorkflowReconcile),
    ),
    command(
        "workflow",
        "activity",
        || M::WorkflowActivity,
        &[
            SESSION,
            JOB,
            positional("path", || M::ActivityPath).required(),
            AFTER,
        ],
        Operation::Job(JobOperation::WorkflowActivity),
    ),
    command(
        "workflow",
        "resume",
        || M::ResumeWorkflow,
        &[SESSION, JOB],
        Operation::Job(JobOperation::WorkflowResume),
    ),
    command(
        "agent",
        "list",
        || M::Agents,
        &[SESSION],
        Operation::Module(Module::Agent),
    ),
    command(
        "agent",
        "get",
        || M::Show,
        &[SESSION, AGENT],
        Operation::Module(Module::Agent),
    ),
    command(
        "agent",
        "executions",
        || M::AgentExecutions,
        &[SESSION, AGENT, CURSOR],
        Operation::Module(Module::Agent),
    ),
    command(
        "agent",
        "inbox",
        || M::AgentInbox,
        &[SESSION, AGENT, CURSOR],
        Operation::Module(Module::Agent),
    ),
    command(
        "agent",
        "execution",
        || M::AgentExecution,
        &[SESSION, AGENT, EXECUTION],
        Operation::Module(Module::Agent),
    ),
    command(
        "agent",
        "activities",
        || M::AgentActivities,
        &[SESSION, AGENT, EXECUTION, CURSOR],
        Operation::Module(Module::Agent),
    ),
    command(
        "agent",
        "transcript",
        || M::AgentTranscript,
        &[SESSION, AGENT, EXECUTION, CURSOR],
        Operation::Module(Module::Agent),
    ),
    command(
        "agent",
        "watch",
        || M::AgentWatch,
        &[SESSION, AGENT, EXECUTION],
        Operation::Module(Module::Agent),
    ),
    command(
        "agent",
        "start",
        || M::AgentStart,
        &[SESSION, FILE, IDEMPOTENCY_KEY],
        Operation::Module(Module::Agent),
    ),
    command(
        "agent",
        "continue",
        || M::AgentContinue,
        &[SESSION, AGENT, FILE, IDEMPOTENCY_KEY],
        Operation::Module(Module::Agent),
    ),
    command(
        "agent",
        "send",
        || M::AgentSend,
        &[
            SESSION,
            AGENT,
            positional("input", || M::AgentNewInput)
                .unless("file")
                .conflicts(&["file"]),
            option("file", || M::File),
            IDEMPOTENCY_KEY,
        ],
        Operation::Module(Module::Agent),
    ),
    command(
        "agent",
        "stop",
        || M::AgentStop,
        &[SESSION, AGENT, IDEMPOTENCY_KEY],
        Operation::Module(Module::Agent),
    ),
    command(
        "agent",
        "recover",
        || M::AgentRecover,
        &[SESSION, AGENT, EXECUTION, IDEMPOTENCY_KEY],
        Operation::Module(Module::Agent),
    ),
    command(
        "agent",
        "reconcile",
        || M::AgentReconcile,
        &[SESSION, AGENT, EXECUTION, FILE, IDEMPOTENCY_KEY],
        Operation::Module(Module::Agent),
    ),
    command(
        "agent",
        "decide",
        || M::Approve,
        &[
            SESSION,
            AGENT,
            EXECUTION,
            positional("approval", || M::ApprovalId).required(),
            positional("decision", || M::Decision)
                .required()
                .choice(DECISIONS),
            option("digest", || M::PreviewDigest),
        ],
        Operation::Module(Module::Agent),
    ),
    command(
        "agent",
        "pending",
        || M::AgentPending,
        &[SESSION],
        Operation::Module(Module::Agent),
    ),
    command(
        "agent",
        "retry",
        || M::AgentRetry,
        &[SESSION],
        Operation::Module(Module::Agent),
    ),
    command(
        "cron",
        "list",
        || M::Crons,
        &[SESSION],
        Operation::Module(Module::Cron),
    ),
    command(
        "cron",
        "get",
        || M::Show,
        &[SESSION, CRON],
        Operation::Module(Module::Cron),
    ),
    command(
        "cron",
        "create",
        || M::CronCreate,
        &[SESSION, FILE, IDEMPOTENCY_KEY],
        Operation::Module(Module::Cron),
    ),
    command(
        "cron",
        "delete",
        || M::CronDelete,
        &[SESSION, CRON],
        Operation::Module(Module::Cron),
    ),
    command(
        "cron",
        "decide",
        || M::CronReview,
        &[
            SESSION,
            CRON,
            positional("action", || M::CronDecision)
                .required()
                .choice(&["run", "skip"]),
        ],
        Operation::Module(Module::Cron),
    ),
    command(
        "cron",
        "fires",
        || M::CronFires,
        &[SESSION, CRON, option("before", || M::Before)],
        Operation::Module(Module::Cron),
    ),
    command(
        "cron",
        "pending",
        || M::CronPending,
        &[SESSION],
        Operation::Module(Module::Cron),
    ),
    command(
        "cron",
        "retry",
        || M::CronRetry,
        &[SESSION],
        Operation::Module(Module::Cron),
    ),
    command(
        "trigger",
        "list",
        || M::Triggers,
        &[],
        Operation::Module(Module::Trigger),
    ),
    command(
        "trigger",
        "get",
        || M::Show,
        &[IDENTIFIER],
        Operation::Module(Module::Trigger),
    ),
    command(
        "trigger",
        "publish",
        || M::TriggerPublish,
        &[TRIGGER_FILE],
        Operation::Module(Module::Trigger),
    ),
    command(
        "trigger",
        "preview",
        || M::TriggerPreview,
        &[TRIGGER_FILE],
        Operation::Module(Module::Trigger),
    ),
    command(
        "trigger",
        "state",
        || M::TriggerState,
        &[IDENTIFIER, TRIGGER_FILE],
        Operation::Module(Module::Trigger),
    ),
    command(
        "trigger",
        "event",
        || M::TriggerEvent,
        &[IDENTIFIER, TRIGGER_FILE],
        Operation::Module(Module::Trigger),
    ),
    command(
        "trigger",
        "history",
        || M::TriggerHistory,
        &[IDENTIFIER, option("before", || M::JobBefore)],
        Operation::Module(Module::Trigger),
    ),
    command(
        "trigger",
        "fire",
        || M::TriggerFire,
        &[IDENTIFIER, positional("fire", || M::TriggerFire).required()],
        Operation::Module(Module::Trigger),
    ),
    command(
        "trigger",
        "decide",
        || M::TriggerDecide,
        &[
            IDENTIFIER,
            positional("fire", || M::TriggerFire).required(),
            TRIGGER_FILE,
        ],
        Operation::Module(Module::Trigger),
    ),
    command(
        "candidate",
        "list",
        || M::Candidates,
        &[SESSION, option("after", || M::CandidateCursor).default("0")],
        Operation::Module(Module::Candidate),
    ),
    command(
        "candidate",
        "get",
        || M::CandidateShow,
        &[SESSION, ATTEMPT],
        Operation::Module(Module::Candidate),
    ),
    command(
        "candidate",
        "choose",
        || M::CandidateChoose,
        &[
            SESSION,
            ATTEMPT,
            positional("candidate", || M::CandidateId).required(),
            CANDIDATE_DIGEST,
        ],
        Operation::Module(Module::Candidate),
    ),
    command(
        "candidate",
        "recover",
        || M::CandidateRecover,
        &[
            SESSION,
            positional("run", || M::RunId).required(),
            ATTEMPT,
            CANDIDATE_DIGEST,
            option("key", || M::CandidateRecoveryKey).required(),
        ],
        Operation::Module(Module::Candidate),
    ),
    command(
        "artifact",
        "export",
        || M::ArtifactExport,
        &[
            SESSION,
            positional("id", || M::ArtifactId).required(),
            option("file", || M::ArtifactFile).required(),
        ],
        Operation::Job(JobOperation::ArtifactExport),
    ),
    command(
        "artifact",
        "import",
        || M::ArtifactImport,
        &[SESSION, option("file", || M::ArtifactMediaFile).required()],
        Operation::Job(JobOperation::ArtifactImport),
    ),
    command(
        "artifact",
        "list",
        || M::MediaAttachments,
        &[SESSION, option("before", || M::Before)],
        Operation::Job(JobOperation::MediaList),
    ),
    command(
        "skill",
        "list",
        || M::SkillCommands,
        &[SESSION],
        Operation::Catalog(CatalogOperation::SkillList),
    ),
    command(
        "capability",
        "list",
        || M::Composition,
        &[SESSION],
        Operation::Catalog(CatalogOperation::CapabilityList),
    ),
    command(
        "config",
        "list",
        || M::ConfigList,
        &[KIND, flag("history", || M::ConfigHistory)],
        Operation::Catalog(CatalogOperation::ConfigList),
    ),
    command(
        "config",
        "get",
        || M::ConfigGet,
        &[
            KIND,
            IDENTIFIER,
            option("revision", || M::Revision).number(1),
        ],
        Operation::Catalog(CatalogOperation::ConfigGet),
    ),
    command(
        "config",
        "publish",
        || M::ConfigPublish,
        &[KIND, FILE],
        Operation::Catalog(CatalogOperation::ConfigPublish),
    ),
    command(
        "driver",
        "list",
        || M::Drivers,
        &[],
        Operation::Catalog(CatalogOperation::DriverList),
    ),
    command(
        "draft",
        "begin",
        || M::RecipeEditorBegin,
        &[
            MODEL_KIND,
            IDENTIFIER,
            positional("revision", || M::Revision).required(),
        ],
        Operation::Module(Module::Draft),
    ),
    command(
        "draft",
        "import",
        || M::RecipeEditorImport,
        &[MODEL_KIND, FILE],
        Operation::Module(Module::Draft),
    ),
    command(
        "draft",
        "set",
        || M::RecipeEditorSet,
        &[
            POINTER,
            positional("jsonValue", || M::RecipeEditorJson).required(),
        ],
        Operation::Module(Module::Draft),
    ),
    command(
        "draft",
        "remove",
        || M::RecipeEditorRemove,
        &[POINTER],
        Operation::Module(Module::Draft),
    ),
    command(
        "draft",
        "pin",
        || M::RecipeEditorPin,
        &[positional("revision", || M::Revision).required()],
        Operation::Module(Module::Draft),
    ),
    command(
        "draft",
        "export",
        || M::RecipeEditorExport,
        &[FILE],
        Operation::Module(Module::Draft),
    ),
    command(
        "draft",
        "get",
        || M::RecipeEditorShow,
        &[],
        Operation::Module(Module::Draft),
    ),
    command(
        "draft",
        "catalog",
        || M::RecipeEditorCatalog,
        &[],
        Operation::Module(Module::Draft),
    ),
    command(
        "draft",
        "validate",
        || M::RecipeEditorValidate,
        &[],
        Operation::Module(Module::Draft),
    ),
    command(
        "draft",
        "publish",
        || M::RecipeEditorPublish,
        &[],
        Operation::Module(Module::Draft),
    ),
    command(
        "draft",
        "retry",
        || M::RecipeEditorRetry,
        &[],
        Operation::Module(Module::Draft),
    ),
    command(
        "draft",
        "discard",
        || M::RecipeEditorDiscard,
        &[],
        Operation::Module(Module::Draft),
    ),
    command(
        "gateway",
        "roster",
        || M::GatewayRoster,
        &[GATEWAY_ID, GATEWAY_REVISION, GATEWAY_LIMIT, AFTER],
        Operation::Module(Module::Gateway),
    ),
    command(
        "credential",
        "get",
        || M::GatewayCredential,
        &[REFERENCE],
        Operation::Module(Module::Credential),
    ),
    command(
        "credential",
        "set",
        || M::GatewaySecretSet,
        &[
            REFERENCE,
            option("expected", || M::Expected).required(),
            option("operation", || M::GatewayOperation).required(),
            option("file", || M::GatewayKeyFile),
            flag("stdin", || M::GatewaySecretPrompt).conflicts(&["file"]),
        ],
        Operation::Module(Module::Credential),
    ),
    command(
        "gateway",
        "usage",
        || M::GatewayUsage,
        &[
            option("from", || M::GatewayFrom).required(),
            option("until", || M::GatewayUntil).required(),
            option("instance", || M::Instance),
            option("call", || M::GatewayUsageCall),
            option("state", || M::GatewayUsageState).choice(USAGE_STATES),
            option("consumer", || M::GatewayConsumers),
            GATEWAY_LIMIT,
            AFTER,
        ],
        Operation::Module(Module::Gateway),
    ),
    command(
        "gateway",
        "status",
        || M::GatewayStatus,
        &[GATEWAY_ID, GATEWAY_REVISION],
        Operation::Module(Module::Gateway),
    ),
    command(
        "gateway",
        "health",
        || M::GatewayHealth,
        &[GATEWAY_ID, GATEWAY_REVISION],
        Operation::Module(Module::Gateway),
    ),
    command(
        "gateway",
        "probe",
        || M::GatewayTestConnection,
        &[GATEWAY_ID, GATEWAY_REVISION],
        Operation::Module(Module::Gateway),
    ),
    command(
        "hook",
        "list",
        || M::HookList,
        &[],
        Operation::Module(Module::Hook),
    ),
    command(
        "mcp",
        "list",
        || M::McpList,
        &[],
        Operation::Module(Module::Mcp),
    ),
    command(
        "mcp",
        "probe",
        || M::McpProbe,
        &[positional("id", || M::Instance).required()],
        Operation::Module(Module::Mcp),
    ),
    command(
        "mcp",
        "setup",
        || M::IdentitySetup,
        &[
            option("issuer", || M::IdentityIssuer).required(),
            option("clientId", || M::IdentityClientId).required(),
            option("file", || M::IdentityFile).required(),
            option("passwordFile", || M::IdentityPasswordFile),
            option("port", || M::IdentityPort).number(1),
        ],
        Operation::Identity(IdentityOperation::Setup),
    ),
    command(
        "mcp",
        "login",
        || M::IdentityLogin,
        &[],
        Operation::Identity(IdentityOperation::Login),
    ),
    command(
        "mcp",
        "show",
        || M::IdentityShow,
        &[],
        Operation::Identity(IdentityOperation::Show),
    ),
    command(
        "mcp",
        "clear",
        || M::IdentityClear,
        &[],
        Operation::Identity(IdentityOperation::Clear),
    ),
    command(
        "research",
        "providers",
        || M::ResearchProviders,
        &[],
        Operation::Module(Module::Research),
    ),
    command(
        "research",
        "session",
        || M::ResearchSession,
        &[SESSION],
        Operation::Module(Module::Research),
    ),
    command(
        "research",
        "inspect",
        || M::ResearchInspect,
        &[SESSION, EVIDENCE],
        Operation::Module(Module::Research),
    ),
    command(
        "config",
        "pending",
        || M::ConfigCheck,
        &[],
        Operation::Catalog(CatalogOperation::ConfigPublication),
    ),
    command(
        "config",
        "retry",
        || M::ConfigRetry,
        &[],
        Operation::Catalog(CatalogOperation::ConfigPublication),
    ),
    command(
        "research",
        "collect",
        || M::ResearchCollect,
        &[
            positional("session", || M::SessionId).unless("file"),
            positional("evidence", || M::ResearchEvidence).unless("file"),
            positional("archive", || M::SourceMemoryArchives).unless("file"),
            RESEARCH_REVISION,
            option("file", || M::ResearchCollectFile)
                .conflicts(&["session", "evidence", "archive"]),
        ],
        Operation::Module(Module::Research),
    ),
    command(
        "research",
        "retry",
        || M::RetrySubmission,
        &[SESSION],
        Operation::Module(Module::Research),
    ),
    command(
        "research",
        "pending",
        || M::PendingSubmission,
        &[SESSION],
        Operation::Module(Module::Research),
    ),
    command(
        "memory",
        "archives",
        || M::SourceMemoryArchives,
        &[],
        Operation::Module(Module::Memory),
    ),
    command(
        "memory",
        "sources",
        || M::SourceMemorySources,
        &[ARCHIVE, ARCHIVE_REVISION, WORKSPACE, AFTER, PAGE_LIMIT],
        Operation::Module(Module::Memory),
    ),
    command(
        "memory",
        "status",
        || M::SourceMemoryStatus,
        &[ARCHIVE, ARCHIVE_REVISION, WORKSPACE],
        Operation::Module(Module::Memory),
    ),
    command(
        "memory",
        "read",
        || M::SourceMemoryRead,
        &[ARCHIVE, ARCHIVE_REVISION, WORKSPACE, SOURCE],
        Operation::Module(Module::Memory),
    ),
    command(
        "memory",
        "import",
        || M::SourceMemoryImport,
        &[
            ARCHIVE,
            ARCHIVE_REVISION,
            WORKSPACE,
            SOURCE,
            FILE,
            option("expected", || M::Revision).default("0"),
            option("key", || M::Key).required(),
        ],
        Operation::Module(Module::Memory),
    ),
    command(
        "memory",
        "delete",
        || M::SourceMemoryDelete,
        &[
            ARCHIVE,
            ARCHIVE_REVISION,
            WORKSPACE,
            SOURCE,
            option("expected", || M::Revision).required(),
            option("key", || M::Key).required(),
        ],
        Operation::Module(Module::Memory),
    ),
    command(
        "memory",
        "search",
        || M::SourceMemorySearch,
        &[
            ARCHIVE,
            ARCHIVE_REVISION,
            WORKSPACE,
            option("query", || M::SourceMemoryQuery).required(),
            option("planFile", || M::SourceMemoryPlan),
            KEY,
        ],
        Operation::Module(Module::Memory),
    ),
    command(
        "memory",
        "page",
        || M::SourceMemoryNext,
        &[
            ARCHIVE,
            ARCHIVE_REVISION,
            WORKSPACE,
            option("queryId", || M::SourceMemoryQuery).required(),
            option("offset", || M::After).default("0"),
            PAGE_LIMIT,
        ],
        Operation::Module(Module::Memory),
    ),
    command(
        "memory",
        "rebuild",
        || M::SourceMemoryRebuild,
        &[ARCHIVE, ARCHIVE_REVISION, WORKSPACE, FILE],
        Operation::Module(Module::Memory),
    ),
    command(
        "memory",
        "inspect",
        || M::SourceMemoryInspect,
        &[ARCHIVE, ARCHIVE_REVISION, WORKSPACE],
        Operation::Module(Module::Memory),
    ),
    command(
        "memory",
        "cleanup",
        || M::SourceMemoryCleanup,
        &[ARCHIVE, ARCHIVE_REVISION, WORKSPACE],
        Operation::Module(Module::Memory),
    ),
    command(
        "memory",
        "call",
        || M::SourceMemoryCall,
        &[
            Parameter {
                accepts: Accepts::MemoryOperation,
                ..positional("operation", || M::SourceMemoryOperation).required()
            },
            FILE,
        ],
        Operation::Module(Module::Memory),
    ),
    command(
        "memory",
        "relay",
        || M::SourceMemoryRelay,
        &[
            ARCHIVE,
            ARCHIVE_REVISION,
            WORKSPACE,
            option("fromLocal", || M::SourceMemoryFromLocal)
                .conflicts(&["fromServer", "fromTokenFile"])
                .unless("fromServer"),
            option("fromServer", || M::SourceMemoryFromServer).requires(&["fromTokenFile"]),
            option("fromTokenFile", || M::SourceMemoryFromToken).requires(&["fromServer"]),
            option("fromArchive", || M::SourceMemoryFromArchive).required(),
            option("fromRevision", || M::Revision).default("1"),
            option("fromWorkspace", || M::SourceMemoryFromWorkspace).required(),
            option("grant", || M::SourceMemoryGrant).required(),
            option("key", || M::Key).required(),
            option("runFile", || M::SourceMemoryRunFile),
            DETACH,
        ],
        Operation::Module(Module::Memory),
    ),
    command(
        "session",
        "open",
        || M::Tui,
        &[SELECTED_SESSION, option("keys", || M::TuiKeys)],
        Operation::Session(SessionOperation::TerminalOpen),
    ),
    command(
        "client",
        "check",
        || M::ClientCheck,
        &[],
        Operation::Client(ClientOperation::Check),
    ),
    command(
        "client",
        "failures",
        || M::ClientFailures,
        &[],
        Operation::Client(ClientOperation::Failures),
    ),
    command(
        "client",
        "completion",
        || M::ClientCompletion,
        &[positional("shell", || M::ClientShell)
            .required()
            .choice(&super::completion::SHELLS)],
        Operation::Client(ClientOperation::Completion),
    ),
    command(
        "client",
        "stats",
        || M::StatisticsCommand,
        &[option("days", || M::StatisticsPeriod)
            .number(1)
            .default("30")],
        Operation::Client(ClientOperation::Statistics),
    ),
    command(
        "client",
        "review",
        || M::ReviewCommand,
        &[option("year", || M::ReviewYear).number(1970)],
        Operation::Client(ClientOperation::Review),
    ),
    command(
        "client",
        "releaseNotes",
        || M::ReleaseNotes,
        &[],
        Operation::Client(ClientOperation::ReleaseNotes),
    ),
    command(
        "client",
        "update",
        || M::UpdateCommand,
        &[
            flag("check", || M::UpdateCheck).conflicts(&["automatic"]),
            option("automatic", || M::UpdateAutomatic).choice(&["on", "off"]),
        ],
        Operation::Client(ClientOperation::Update),
    ),
    command(
        "language",
        "set",
        || M::SaveLanguage,
        &[positional("language", || M::Language)
            .required()
            .choice(&crate::registry::LANGUAGES)],
        Operation::LanguageSet,
    ),
    command(
        "location",
        "set",
        || M::SaveLocation,
        &[
            positional("latitude", || M::Latitude)
                .required()
                .degrees(crate::sky::LATITUDE_LIMIT),
            positional("longitude", || M::Longitude)
                .required()
                .degrees(crate::sky::LONGITUDE_LIMIT),
        ],
        Operation::LocationSet,
    ),
    command(
        "stage",
        "list",
        || M::ListStage,
        &[],
        Operation::Stage(StageOperation::List),
    ),
    command(
        "stage",
        "show",
        || M::ShowStage,
        &[STAGE_ELEMENT],
        Operation::Stage(StageOperation::Show),
    ),
    command(
        "stage",
        "enable",
        || M::EnableStage,
        &[STAGE_ELEMENT.required()],
        Operation::Stage(StageOperation::Enable),
    ),
    command(
        "stage",
        "disable",
        || M::DisableStage,
        &[STAGE_ELEMENT.required()],
        Operation::Stage(StageOperation::Disable),
    ),
    command(
        "stage",
        "configure",
        || M::ConfigureStage,
        &[
            option("maxObjects", || M::StageMaxObjects).number(0),
            option("emptyPercent", || M::StageEmptyPercent).number(0),
        ],
        Operation::Stage(StageOperation::Configure),
    ),
];

/// The command a noun and verb name.
pub fn find(noun: &str, verb: &str) -> Option<&'static CommandSpec> {
    COMMANDS
        .iter()
        .find(|command| command.noun == noun && command.verb == verb)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Locale;
    #[test]
    fn everyCommandBelongsToADeclaredNounAndIsNamedOnce() {
        for (index, command) in COMMANDS.iter().enumerate() {
            assert!(
                NOUNS.iter().any(|noun| noun.name == command.noun),
                "{} {}",
                command.noun,
                command.verb
            );
            assert!(
                !COMMANDS[..index]
                    .iter()
                    .any(|other| other.noun == command.noun && other.verb == command.verb),
                "{} {}",
                command.noun,
                command.verb
            );
            for word in [command.noun, command.verb]
                .into_iter()
                .chain(command.parameters.iter().map(|parameter| parameter.name))
            {
                assert!(
                    word.starts_with(|first: char| first.is_ascii_lowercase())
                        && word.chars().all(|letter| letter.is_ascii_alphanumeric()),
                    "{word} is not camelCase"
                );
            }
        }
        for noun in NOUNS {
            assert!(COMMANDS.iter().any(|command| command.noun == noun.name));
        }
    }
    #[test]
    fn everyLabelHasTextInEveryLanguage() {
        for language in ["en", "zh-Hans", "la"] {
            let locale = Locale::new(language);
            for noun in NOUNS {
                assert!(!locale.t((noun.label)()).is_empty());
            }
            for command in COMMANDS {
                assert!(!locale.t((command.label)()).is_empty());
                for parameter in command.parameters {
                    assert!(!locale.t((parameter.label)()).is_empty());
                }
            }
        }
    }
}
