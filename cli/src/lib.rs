pub mod activity;
pub mod agents;
pub mod app;
pub mod approvalMode;
pub mod candidates;
pub mod canvas;
pub mod compactionWindow;
pub mod composition;
pub(crate) mod computer;
pub mod context;
pub mod crons;
pub mod durable;
pub mod effects;
pub mod gateway;
pub mod hooks;
pub mod inputs;
pub mod mcp;
pub mod messages;
pub mod modelEditor;
pub mod output;
pub mod permissionRules;
pub mod ports;
pub mod present;
mod promptLanguages;
pub mod registry;
pub mod research;
pub mod skills;
pub mod sky;
pub mod sourceMemory;
pub mod statistics;
pub mod terminal;
pub mod terminalJob;
pub mod tools;
pub mod transcript;
pub mod transport;
pub mod views;
pub mod wire;
use armillaryProtocol::FaultClass;
use fluent_bundle::{FluentArgs, FluentBundle, FluentResource};
use messages::Message;
use registry::{DEFAULT_LANGUAGE_POSITION, LANGUAGES, languagePosition};

pub struct Locale {
    pub language: &'static str,
    bundle: FluentBundle<FluentResource>,
}
impl Locale {
    pub fn new(language: &str) -> Self {
        let (language, source) = catalog(language);
        let resource =
            FluentResource::try_new(source.to_string()).expect("Checked Fluent resource");
        let mut bundle = FluentBundle::new(vec![language.parse().expect("Checked locale")]);
        bundle.set_use_isolating(false);
        bundle
            .add_resource(resource)
            .expect("Unique checked message IDs");
        Self { language, bundle }
    }
    pub fn t(&self, message: Message<'_>) -> String {
        let (key, args) = message.parts();
        self.format(key, &args).expect("Checked message parameters")
    }
    pub fn format(&self, key: &str, args: &FluentArgs<'_>) -> Result<String, String> {
        let message = self
            .bundle
            .get_message(key)
            .ok_or_else(|| format!("Missing translation: {key}"))?;
        let pattern = message
            .value()
            .ok_or_else(|| format!("Missing message value: {key}"))?;
        let mut errors = Vec::new();
        let text = self
            .bundle
            .format_pattern(pattern, Some(args), &mut errors)
            .into_owned();
        if !errors.is_empty() {
            return Err(format!("Invalid message arguments: {key}"));
        }
        Ok(text)
    }
    pub fn state(&self, state: &str) -> String {
        // Wire state value to message; a state without a message is shown as received.
        let message = match state {
            "awaitingPermission" | "waitingApproval" => Message::StateAwaitingPermission,
            "active" => Message::StateActive,
            "approved" => Message::StateApproved,
            "blocked" => Message::StateBlocked,
            "cancelled" => Message::StateCancelled,
            "captured" => Message::StateCaptured,
            "closed" => Message::StateClosed,
            "closing" => Message::StateClosing,
            "completed" => Message::StateCompleted,
            "consumed" => Message::StateConsumed,
            "deleted" => Message::StateDeleted,
            "disabled" => Message::StateDisabled,
            "denied" => Message::StateDenied,
            "enabled" => Message::StateEnabled,
            "expired" => Message::StateExpired,
            "exited" => Message::StateExited,
            "timedOut" => Message::StateTimedOut,
            "exhausted" => Message::StateExhausted,
            "failed" => Message::StateFailed,
            "interrupted" => Message::StateInterrupted,
            "missed" => Message::StateMissed,
            "omitted" => Message::StateOmitted,
            "paused" => Message::StatePaused,
            "pausing" => Message::StatePausing,
            "pending" => Message::StatePending,
            "queued" => Message::StateQueued,
            "ready" => Message::StateReady,
            "reconcileRequired" => Message::StateReconcileRequired,
            "revoked" => Message::StateRevoked,
            "running" => Message::StateRunning,
            "scheduled" => Message::StateScheduled,
            "skipped" => Message::StateSkipped,
            "stopped" => Message::StateStopped,
            "unknown" => Message::StateUnknown,
            "submitted" => Message::StateSubmitted,
            "unavailable" => Message::StateUnavailable,
            "waiting" => Message::StateWaiting,
            "withdrawn" => Message::StateWithdrawn,
            "idle" => Message::StateIdle,
            "working" => Message::StateWorking,
            _ => return state.into(),
        };
        self.t(message)
    }
    /// The text of a fault: the text of its exact code, else of its domain
    /// in its class, else of its domain, else of its class, else the code
    /// itself as a diagnostic.
    pub fn error(&self, error: &transport::Failure, server: &str) -> String {
        let code = error.code.as_str();
        let domain = code.split('.').next();
        let text = CODE_TEXT
            .iter()
            .find(|row| row.0 == code)
            .map(|row| row.1)
            .or_else(|| scopeText(domain, Some(&error.class)))
            .or_else(|| scopeText(domain, None))
            .or_else(|| scopeText(None, Some(&error.class)));
        self.t(match text {
            Some(text) => text(server),
            None => Message::UnknownError { code },
        })
    }
}
/// The text of one fault row, given the server the client talks to.
type FaultText = for<'a> fn(&'a str) -> Message<'a>;
/// Codes whose text says more than the text of their domain.
const CODE_TEXT: &[(&str, FaultText)] = &[
    ("argument.localDetach", |_| Message::LocalDetachError),
    ("session.notFound", |_| Message::SessionNotFound),
    ("argument.insecureServer", |_| Message::InsecureServerError),
    ("file.keyPermissions", |_| Message::KeyPermissionsError),
    ("file.key", |_| Message::KeyFileError),
    ("auth.scopeMissing", |_| Message::AuthScopeMissing),
    ("auth.keyInvalid", |_| Message::AuthKeyEnded),
    ("auth.keyExpired", |_| Message::AuthKeyEnded),
    ("auth.keyRevoked", |_| Message::AuthKeyEnded),
    ("auth.principalDisabled", |_| Message::AuthPrincipalDisabled),
    ("auth.delegationExceeded", |_| {
        Message::AuthDelegationExceeded
    }),
    ("argument.control", |_| Message::ControlsError),
    ("file.settingsInvalid", |_| Message::SettingsInvalidError),
    ("file.conflict", |_| Message::FileVersionConflict),
    ("file.match", |_| Message::FileEditMatch),
    ("terminal.tty", |_| Message::TuiTty),
    ("terminal.keys", |_| Message::TuiKeyError),
    ("terminal.layout", |_| Message::WorkbenchLayoutError),
    ("terminal.draftBusy", |_| Message::TuiDraftBusy),
    ("terminal.storage", |_| Message::TuiPrivateState),
    ("terminal.limit", |_| Message::TuiLimit),
    ("terminal.herdr", |_| Message::HerdrReportError),
    ("terminal.command", |_| Message::TuiCommandError),
    ("submission.pending", |_| Message::SubmissionPending),
    ("submission.storage", |_| Message::SubmissionStorage),
    ("submission.busy", |_| Message::SubmissionBusy),
    ("submission.empty", |_| Message::SubmissionEmpty),
    ("recipe_editor.locked", |_| Message::RecipeEditorLocked),
    ("recipe_editor.empty", |_| Message::RecipeEditorEmpty),
    ("recipe_editor.storage", |_| Message::RecipeEditorStorage),
    ("recipe_editor.busy", |_| Message::RecipeEditorStorage),
    ("recipe_editor.conflict", |_| Message::RecipeEditorConflict),
    ("recipe_editor.receipt", |_| Message::RecipeEditorConflict),
    ("recipe_editor.catalog", |_| {
        Message::RecipeEditorCatalogError
    }),
    ("approval.localInteractiveRequired", |_| {
        Message::LocalApprovalError
    }),
    ("approval.previewMismatch", |_| {
        Message::ApprovalPreviewError
    }),
    ("candidate.localInteractiveRequired", |_| {
        Message::CandidateLocalInteractive
    }),
    ("client.check", |_| Message::ClientCheckError),
    ("client.updateAbsent", |_| Message::UpdateAbsentError),
    ("client.updateFailed", |_| Message::UpdateFailedError),
    ("client.updateInvalid", |_| Message::UpdateInvalidError),
    ("client.updateManaged", |_| Message::UpdateManagedError),
    ("client.updateRunning", |_| Message::UpdateRunningError),
    ("identity.login", |_| Message::IdentityLoginError),
    ("identity.unset", |_| Message::IdentityUnsetError),
    ("session.busy", |_| Message::SessionBusyError),
    ("project.editorInstall", |_| {
        Message::ProjectEditorInstallError
    }),
    ("project.editor", |_| Message::ProjectEditorError),
    ("project.plugin", |_| Message::ProjectPluginError),
    ("project.sshSystem", |_| Message::ProjectSshSystemError),
    ("project.json", |_| Message::ProjectJsonError),
    ("project.model", |_| Message::ProjectModelError),
    ("project.noModel", |_| Message::ProjectNoModelError),
    ("project.selectModel", |_| Message::ProjectSelectModelError),
    ("project.turnLimit", |_| Message::ProjectTurnLimitError),
    ("project.call", |_| Message::CallError),
    ("project.cancel", |_| Message::ProjectCancelError),
    ("project.unknownCommand", |_| Message::ProjectUnknownCommand),
    ("project.command", |_| Message::ProjectCommandError),
    ("research.command", |_| Message::ResearchTerminalHelp),
    ("exec.changed", |_| Message::CommandChanged),
    ("exec.previewChanged", |_| Message::CommandChanged),
    ("exec.timeout", |_| Message::CommandTimeoutError),
    ("permission.execApproval", |_| {
        Message::CommandApprovalRequired
    }),
    ("search.pattern", |_| Message::SearchPatternError),
    ("budget.legacyAttempt", |_| Message::BudgetLegacyAttempt),
    ("model.generationTimeout", |_| {
        Message::ModelGenerationTimeoutError
    }),
    ("workflow.signalConflict", |_| Message::WorkflowSignalError),
    ("workflow.signalKey", |_| Message::WorkflowSignalError),
    ("workflow.signalName", |_| Message::WorkflowSignalError),
    ("workflow.signalState", |_| Message::WorkflowSignalError),
    ("workflow.waitNotFound", |_| Message::WorkflowSignalError),
];
/// Text by fault domain, the first segment of a code, and fault class. A row
/// without a class holds for every class of its domain; a row without a
/// domain holds for every domain of its class.
const SCOPE_TEXT: &[(Option<&str>, Option<FaultClass>, FaultText)] = &[
    (Some("research"), Some(FaultClass::Unsupported), |_| {
        Message::ResearchUnsupported
    }),
    (Some("hook"), Some(FaultClass::Unsupported), |_| {
        Message::HookUnsupported
    }),
    (Some("mcp"), Some(FaultClass::Unsupported), |_| {
        Message::McpUnsupported
    }),
    (Some("gateway"), Some(FaultClass::Unsupported), |_| {
        Message::GatewayUnsupported
    }),
    (Some("memory"), Some(FaultClass::Unsupported), |_| {
        Message::SourceMemoryUnsupported
    }),
    (Some("agent"), Some(FaultClass::Unsupported), |_| {
        Message::AgentUnsupported
    }),
    (Some("trigger"), Some(FaultClass::Unsupported), |_| {
        Message::TriggerUnavailable
    }),
    (Some("connection"), None, |server| {
        Message::ConnectionError { server }
    }),
    (Some("auth"), None, |_| Message::AuthError),
    (Some("config"), None, |_| Message::ConfigError),
    (Some("prompt"), None, |_| Message::ConfigError),
    (Some("binding"), None, |_| Message::ConfigError),
    (Some("instance"), None, |_| Message::ConfigError),
    (Some("snapshot"), None, |_| Message::ConfigError),
    (Some("permissionRule"), None, |_| {
        Message::PermissionRuleError
    }),
    (Some("permission"), None, |_| Message::PermissionError),
    (Some("workspace"), None, |_| Message::PermissionError),
    (Some("model"), None, |_| Message::ModelError),
    (Some("call"), None, |_| Message::CallError),
    (Some("controls"), None, |_| Message::ControlsError),
    (Some("principal"), None, |_| Message::PrincipalError),
    (Some("budget"), None, |_| Message::ModelError),
    (Some("driver"), None, |_| Message::ModelError),
    (Some("capability"), None, |_| Message::CapabilityError),
    (Some("workflow"), None, |_| Message::WorkflowError),
    (Some("storage"), None, |_| Message::StorageError),
    (Some("artifact"), None, |_| Message::StorageError),
    (Some("backup"), None, |_| Message::StorageError),
    (Some("session"), None, |_| Message::SessionError),
    (Some("run"), None, |_| Message::SessionError),
    (Some("idempotency"), None, |_| Message::SessionError),
    (Some("protocol"), None, |_| Message::ProtocolError),
    (Some("events"), None, |_| Message::ProtocolError),
    (Some("approval"), None, |_| Message::ApprovalError),
    (Some("platform"), None, |_| Message::PlatformError),
    (Some("worker"), None, |_| Message::WorkerError),
    (Some("tool"), None, |_| Message::WorkerError),
    (Some("task"), None, |_| Message::TaskError),
    (Some("project"), None, |_| Message::ProjectError),
    (Some("argument"), None, |_| Message::ArgumentError),
    (Some("file"), None, |_| Message::FileError),
    (Some("research"), None, |_| Message::ResearchError),
    (Some("hook"), None, |_| Message::HookError),
    (Some("mcp"), None, |_| Message::McpError),
    (Some("gateway"), None, |_| Message::GatewayError),
    (Some("secret"), None, |_| Message::GatewayError),
    (Some("memory"), None, |_| Message::SourceMemoryError),
    (Some("agent"), None, |_| Message::AgentError),
    (Some("compaction"), None, |_| Message::ErrorCompaction),
    (Some("skill"), None, |_| Message::SkillCommandError),
    (Some("cron"), None, |_| Message::CronError),
    (Some("input"), None, |_| Message::InputError),
    (Some("trigger"), None, |_| Message::TriggerError),
    (Some("recipe_editor"), None, |_| Message::RecipeEditorInput),
    (None, Some(FaultClass::Unauthorized), |_| Message::AuthError),
    (None, Some(FaultClass::Forbidden), |_| {
        Message::PermissionError
    }),
    (None, Some(FaultClass::Internal), |_| Message::StorageError),
    (None, Some(FaultClass::Upstream), |_| Message::ModelError),
];
/// The text of the row with exactly this domain and class.
fn scopeText(domain: Option<&str>, class: Option<&FaultClass>) -> Option<FaultText> {
    SCOPE_TEXT
        .iter()
        .find(|row| row.0 == domain && row.1.as_ref() == class)
        .map(|row| row.2)
}
/// Registers the message catalog of each language under the registry's own
/// tag for it. A tag the registry lacks does not compile; the catalog is the
/// file its language names, which only a literal can include.
macro_rules! catalogs {
    ($($tag:literal,)*) => {
        [$((
            LANGUAGES[languagePosition($tag)],
            include_str!(concat!("../../locales/", $tag, "/messages.ftl")),
        ),)*]
    };
}
/// The message catalog of each registry language, in registry order.
const CATALOGS: [(&str, &str); LANGUAGES.len()] = catalogs!["zh-Hans", "en", "la",];
/// The language and catalog a language setting or an environment locale
/// selects: those of the registry language with the same primary subtag, or
/// those of the default language.
fn catalog(language: &str) -> (&'static str, &'static str) {
    let primary = |tag: &str| {
        tag.split(['-', '_', '.'])
            .next()
            .map(str::to_ascii_lowercase)
    };
    CATALOGS
        .iter()
        .copied()
        .find(|(candidate, _)| primary(candidate) == primary(language))
        // A language outside the registry is answered in the default one.
        .unwrap_or(CATALOGS[DEFAULT_LANGUAGE_POSITION])
}
pub fn normalize(language: &str) -> &'static str {
    catalog(language).0
}
pub fn formatDate(value: &str) -> Result<String, String> {
    let time = time::OffsetDateTime::parse(value, &time::format_description::well_known::Rfc3339)
        .map_err(|error| error.to_string())?
        .to_offset(time::UtcOffset::UTC);
    Ok(format!(
        "{:04}-{:02}-{:02} {:02}:{:02} UTC",
        time.year(),
        u8::from(time.month()),
        time.day(),
        time.hour(),
        time.minute()
    ))
}

pub mod sessionLabels;
pub mod triggers;
mod waits;
pub mod workbench;
pub mod worktrees;

#[cfg(test)]
mod errorText {
    use super::*;
    use registry::DEFAULT_LANGUAGE;
    use transport::Failure;
    fn classed(code: &str, class: FaultClass) -> Failure {
        Failure {
            class,
            ..Failure::new(code, "")
        }
    }
    #[test]
    fn runtimeFaultCodesHaveTheirOwnTextInEveryLanguage() {
        for language in LANGUAGES {
            let locale = Locale::new(language);
            let text = |code: &str| locale.error(&Failure::new(code, ""), "");
            assert_eq!(text("task.panic"), locale.t(Message::TaskError));
            assert_eq!(text("task.aborted"), locale.t(Message::TaskError));
            assert_eq!(
                text("model.generationTimeout"),
                locale.t(Message::ModelGenerationTimeoutError)
            );
            assert_ne!(text("model.generationTimeout"), text("model.http"));
            assert_eq!(text("model.http"), locale.t(Message::ModelError));
            assert_eq!(
                text("run.invalidTransition"),
                locale.t(Message::SessionError)
            );
            assert_eq!(text("artifact.corrupt"), locale.t(Message::StorageError));
            assert_eq!(text("storage.db"), locale.t(Message::StorageError));
            assert_eq!(text("auth.required"), locale.t(Message::AuthError));
            assert_eq!(text("config.intervals"), locale.t(Message::ConfigError));
            assert_eq!(text("agent.busy"), locale.t(Message::AgentError));
            for row in CODE_TEXT {
                assert_eq!(text(row.0), locale.t((row.1)("")));
            }
        }
    }
    #[test]
    fn textFollowsCodeThenDomainInClassThenDomainThenClass() {
        let locale = Locale::new(DEFAULT_LANGUAGE);
        let unknown = |code: &str| locale.t(Message::UnknownError { code });
        // A code without text of its own takes the text of its domain.
        for (code, message) in [
            ("research.future", Message::ResearchError),
            ("platform.future", Message::PlatformError),
            ("mcp.future", Message::McpError),
            ("gateway.future", Message::GatewayError),
            ("secret.future", Message::GatewayError),
            ("memory.future", Message::SourceMemoryError),
            ("agent.future", Message::AgentError),
            ("cron.future", Message::CronError),
            ("input.future", Message::InputError),
            ("trigger.future", Message::TriggerError),
            ("skill.future", Message::SkillCommandError),
            ("compaction.future", Message::ErrorCompaction),
            ("workflow.signalFuture", Message::WorkflowError),
            ("recipe_editor.future", Message::RecipeEditorInput),
            ("argument.future", Message::ArgumentError),
            ("events.resetRequired", Message::ProtocolError),
        ] {
            assert_eq!(
                locale.error(&Failure::new(code, ""), "host"),
                locale.t(message),
                "{code}"
            );
        }
        // The class narrows the text of a domain that has a row for it.
        for (code, message) in [
            ("research.future", Message::ResearchUnsupported),
            ("mcp.future", Message::McpUnsupported),
            ("gateway.future", Message::GatewayUnsupported),
            ("memory.future", Message::SourceMemoryUnsupported),
            ("agent.future", Message::AgentUnsupported),
            ("trigger.unavailable", Message::TriggerUnavailable),
            ("cron.unavailable", Message::CronError),
        ] {
            assert_eq!(
                locale.error(&classed(code, FaultClass::Unsupported), ""),
                locale.t(message),
                "{code}"
            );
        }
        assert_eq!(
            locale.error(&Failure::unsupported("research.unsupported", ""), ""),
            locale.t(Message::ResearchUnsupported)
        );
        // A domain without text takes the text of the class the Host sent.
        assert_eq!(
            locale.error(&classed("future.refused", FaultClass::Forbidden), ""),
            locale.t(Message::PermissionError)
        );
        assert_eq!(
            locale.error(&classed("future.upstream", FaultClass::Upstream), ""),
            locale.t(Message::ModelError)
        );
        // Neither domain nor class has text: the code is the diagnostic.
        for code in ["future.refused", "request.tooLarge", "undotted"] {
            assert_eq!(locale.error(&Failure::new(code, ""), "host"), unknown(code));
        }
        // An exact code keeps its text in any class.
        assert_eq!(
            locale.error(&classed("research.command", FaultClass::Internal), ""),
            locale.t(Message::ResearchTerminalHelp)
        );
        for code in transport::CONNECTION_FAULTS {
            assert_eq!(
                locale.error(&Failure::new(code, ""), "host"),
                locale.t(Message::ConnectionError { server: "host" })
            );
        }
    }
    #[test]
    fn everyFaultRowIsReachableAndHasTextInEveryLanguage() {
        for (index, row) in CODE_TEXT.iter().enumerate() {
            assert!(
                CODE_TEXT[..index].iter().all(|earlier| earlier.0 != row.0),
                "{}",
                row.0
            );
        }
        for (index, row) in SCOPE_TEXT.iter().enumerate() {
            assert!(row.0.is_some() || row.1.is_some());
            assert!(
                SCOPE_TEXT[..index]
                    .iter()
                    .all(|earlier| (earlier.0, &earlier.1) != (row.0, &row.1)),
                "{:?} {:?}",
                row.0,
                row.1
            );
        }
        for language in LANGUAGES {
            let locale = Locale::new(language);
            for text in CODE_TEXT
                .iter()
                .map(|row| row.1)
                .chain(SCOPE_TEXT.iter().map(|row| row.2))
            {
                assert!(!locale.t(text("host")).is_empty());
            }
        }
    }
    #[test]
    fn everyRegistryLanguageHasItsCatalogAndEnvironmentLocalesSelectIt() {
        for (index, language) in LANGUAGES.iter().enumerate() {
            assert_eq!(CATALOGS[index].0, *language);
            assert_eq!(Locale::new(language).language, *language);
            assert_eq!(normalize(&language.to_uppercase()), *language);
        }
        for (value, language) in [
            ("zh_CN.UTF-8", "zh-Hans"),
            ("zh", "zh-Hans"),
            ("la_VA", "la"),
            ("la-VA", "la"),
            ("en_US.UTF-8", "en"),
            ("C", DEFAULT_LANGUAGE),
            ("lat", DEFAULT_LANGUAGE),
            ("", DEFAULT_LANGUAGE),
        ] {
            assert_eq!(normalize(value), language, "{value}");
        }
    }
}
