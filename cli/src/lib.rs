pub mod Activity;
pub mod Agents;
pub mod App;
pub mod ApprovalMode;
pub mod Candidates;
pub mod Canvas;
pub mod CompactionWindow;
pub mod Composition;
pub(crate) use ArmillaryClientCore::Device;
pub mod Context;
pub mod Crons;
pub use ArmillaryClientCore::Durable;
pub mod Effects;
pub mod Gateway;
pub mod Hooks;
pub mod HostReadings;
pub mod Inputs;
pub mod Mcp;
pub mod Messages;
pub mod ModelEditor;
pub mod Output;
pub mod PermissionRules;
pub use ArmillaryClientCore::Ports;
pub mod Present;
use ArmillaryClientCore::PromptLanguages;
pub use ArmillaryClientCore::Registry;
pub mod Research;
pub mod Skills;
pub mod Sky;
pub mod SourceMemory;
pub mod Terminal;
pub mod TerminalJob;
pub mod Tools;
pub mod Transcript;
pub mod UsageStatistics;
pub use ArmillaryClientCore::Transport;
pub mod Views;
pub use ArmillaryClientCore::Wire;
use ArmillaryProtocol::FaultClass;
use Messages::Message;
use Registry::{DefaultLanguagePosition, Languages};
use fluent_bundle::{FluentArgs, FluentBundle, FluentResource};

pub struct Locale {
    pub Language: &'static str,
    Bundle: FluentBundle<FluentResource>,
    /// The default language's messages, for those this language lacks.
    Fallback: Option<FluentBundle<FluentResource>>,
}
/// The messages of the language at `Position`.
fn Bundle(Position: usize) -> FluentBundle<FluentResource> {
    let Resource =
        FluentResource::try_new(ArmillaryClientCore::Languages::Catalogs[Position].to_string())
            .expect("Checked Fluent resource");
    let mut Bundle = FluentBundle::new(vec![Languages[Position].parse().expect("Checked locale")]);
    Bundle.set_use_isolating(false);
    Bundle
        .add_resource(Resource)
        .expect("Unique checked message IDs");
    Bundle
}
impl Locale {
    pub fn New(Language: &str) -> Self {
        let Position = CatalogPosition(Language);
        Self {
            Language: Languages[Position],
            Bundle: Bundle(Position),
            Fallback: (Position != DefaultLanguagePosition)
                .then(|| Bundle(DefaultLanguagePosition)),
        }
    }
    pub fn T(&self, Phrase: Message<'_>) -> String {
        let (Key, Args) = Phrase.Parts();
        self.Format(Key, &Args).expect("Checked message parameters")
    }
    pub fn Format(&self, Key: &str, Args: &FluentArgs<'_>) -> Result<String, String> {
        // A message this language lacks is shown in the default language.
        let Bundle = match (&self.Fallback, self.Bundle.has_message(Key)) {
            (Some(Fallback), false) => Fallback,
            _ => &self.Bundle,
        };
        let Phrase = Bundle
            .get_message(Key)
            .ok_or_else(|| format!("Missing translation: {Key}"))?;
        let Pattern = Phrase
            .value()
            .ok_or_else(|| format!("Missing message value: {Key}"))?;
        let mut Errors = Vec::new();
        let Text = Bundle
            .format_pattern(Pattern, Some(Args), &mut Errors)
            .into_owned();
        if !Errors.is_empty() {
            return Err(format!("Invalid message arguments: {Key}"));
        }
        Ok(Text)
    }
    pub fn State(&self, State: &str) -> String {
        // Wire state value to message; a state without a message is shown as received.
        let Phrase = match State {
            "AwaitingPermission" | "WaitingApproval" => Message::StateAwaitingPermission,
            "Active" => Message::StateActive,
            "Approved" => Message::StateApproved,
            "Blocked" => Message::StateBlocked,
            "Cancelled" => Message::StateCancelled,
            "Captured" => Message::StateCaptured,
            "Closed" => Message::StateClosed,
            "Closing" => Message::StateClosing,
            "Completed" => Message::StateCompleted,
            "Consumed" => Message::StateConsumed,
            "Deleted" => Message::StateDeleted,
            "Disabled" => Message::StateDisabled,
            "Denied" => Message::StateDenied,
            "Enabled" => Message::StateEnabled,
            "Expired" => Message::StateExpired,
            "Exited" => Message::StateExited,
            "TimedOut" => Message::StateTimedOut,
            "Exhausted" => Message::StateExhausted,
            "Failed" => Message::StateFailed,
            "Interrupted" => Message::StateInterrupted,
            "Missed" => Message::StateMissed,
            "Omitted" => Message::StateOmitted,
            "Paused" => Message::StatePaused,
            "Pausing" => Message::StatePausing,
            "Pending" => Message::StatePending,
            "Queued" => Message::StateQueued,
            "Ready" => Message::StateReady,
            "ReconcileRequired" => Message::StateReconcileRequired,
            "Revoked" => Message::StateRevoked,
            "Running" => Message::StateRunning,
            "Scheduled" => Message::StateScheduled,
            "Skipped" => Message::StateSkipped,
            "Stopped" => Message::StateStopped,
            "Unknown" => Message::StateUnknown,
            "Submitted" => Message::StateSubmitted,
            "Unavailable" => Message::StateUnavailable,
            "Waiting" => Message::StateWaiting,
            "Withdrawn" => Message::StateWithdrawn,
            "Idle" => Message::StateIdle,
            "Working" => Message::StateWorking,
            _ => return State.into(),
        };
        self.T(Phrase)
    }
    /// The text of a fault: the text of its exact code, else of its domain
    /// in its class, else of its domain, else of its class, else the code
    /// itself as a diagnostic.
    pub fn Error(&self, Error: &Transport::Failure, Server: &str) -> String {
        let Code = Error.Code.as_str();
        if Code == "Device.Duplicate" {
            let Host = crate::Present::LabelOr(&Error.Params["Host"], "?");
            return self.T(Message::DeviceDuplicateError { Host });
        }
        let Domain = Code.split('.').next();
        let Text = CodeText
            .iter()
            .find(|Row| Row.0 == Code)
            .map(|Row| Row.1)
            .or_else(|| ScopeText(Domain, Some(&Error.Class)))
            .or_else(|| ScopeText(Domain, None))
            .or_else(|| ScopeText(None, Some(&Error.Class)));
        self.T(match Text {
            Some(Text) => Text(Server),
            None => Message::UnknownError { Code },
        })
    }
}
/// The text of one fault row, given the server the client talks to.
type FaultText = for<'a> fn(&'a str) -> Message<'a>;
/// Codes whose text says more than the text of their domain.
const CodeText: &[(&str, FaultText)] = &[
    ("Session.NotFound", |_| Message::SessionNotFound),
    ("Execution.NotFound", |_| Message::DeviceProgramMissingError),
    ("Instance.Ambiguous", |_| Message::InstanceAmbiguous),
    ("Instance.NotFound", |_| Message::InstanceNotFound),
    ("Argument.InsecureServer", |_| Message::InsecureServerError),
    ("File.KeyPermissions", |_| Message::KeyPermissionsError),
    ("File.Key", |_| Message::KeyFileError),
    ("Auth.ScopeMissing", |_| Message::AuthScopeMissing),
    ("Auth.KeyInvalid", |_| Message::AuthKeyEnded),
    ("Auth.KeyExpired", |_| Message::AuthKeyEnded),
    ("Auth.KeyRevoked", |_| Message::AuthKeyEnded),
    ("Auth.PrincipalDisabled", |_| Message::AuthPrincipalDisabled),
    ("Auth.DelegationExceeded", |_| {
        Message::AuthDelegationExceeded
    }),
    ("Argument.Control", |_| Message::ControlsError),
    ("File.SettingsInvalid", |_| Message::SettingsInvalidError),
    ("File.Conflict", |_| Message::FileVersionConflict),
    ("File.Match", |_| Message::FileEditMatch),
    ("Terminal.Tty", |_| Message::TuiTty),
    ("Terminal.Keys", |_| Message::TuiKeyError),
    ("Terminal.Layout", |_| Message::WorkbenchLayoutError),
    ("Terminal.DraftBusy", |_| Message::TuiDraftBusy),
    ("Terminal.Storage", |_| Message::TuiPrivateState),
    ("Terminal.Limit", |_| Message::TuiLimit),
    ("Terminal.Herdr", |_| Message::HerdrReportError),
    ("Terminal.Command", |_| Message::TuiCommandError),
    ("Submission.Pending", |_| Message::SubmissionPending),
    ("Submission.Storage", |_| Message::SubmissionStorage),
    ("Submission.Busy", |_| Message::SubmissionBusy),
    ("Submission.Empty", |_| Message::SubmissionEmpty),
    ("RecipeEditor.Locked", |_| Message::RecipeEditorLocked),
    ("RecipeEditor.Empty", |_| Message::RecipeEditorEmpty),
    ("RecipeEditor.Storage", |_| Message::RecipeEditorStorage),
    ("RecipeEditor.Busy", |_| Message::RecipeEditorStorage),
    ("RecipeEditor.Conflict", |_| Message::RecipeEditorConflict),
    ("RecipeEditor.Receipt", |_| Message::RecipeEditorConflict),
    ("RecipeEditor.Catalog", |_| {
        Message::RecipeEditorCatalogError
    }),
    ("Approval.Stale", |_| Message::TuiNoApproval),
    ("Approval.ReviewPending", |_| Message::ApprovalReviewPending),
    ("Approval.PreviewMismatch", |_| {
        Message::ApprovalPreviewError
    }),
    ("Client.Check", |_| Message::ClientCheckError),
    ("Client.UpdateAbsent", |_| Message::UpdateAbsentError),
    ("Client.UpdateFailed", |_| Message::UpdateFailedError),
    ("Client.UpdateInvalid", |_| Message::UpdateInvalidError),
    ("Client.UpdateManaged", |_| Message::UpdateManagedError),
    ("Client.UpdateRunning", |_| Message::UpdateRunningError),
    ("Identity.Login", |_| Message::IdentityLoginError),
    ("Identity.Unset", |_| Message::IdentityUnsetError),
    ("Session.Busy", |_| Message::SessionBusyError),
    ("Device.NameTaken", |_| Message::DeviceNameTakenError),
    ("Device.PairingInput", |_| Message::DevicePairingInput),
    ("Device.PairingUnknown", |_| Message::DevicePairingUnknown),
    ("Device.PairingRejected", |_| Message::DevicePairingRejected),
    ("Device.Verification", |_| Message::DeviceVerification),
    ("Device.EndpointTaken", |_| Message::DeviceEndpointTaken),
    ("Device.Unpaired", |_| Message::DeviceUnpaired),
    ("Device.InUse", |_| Message::DeviceInUse),
    ("Device.Moved", |_| Message::DeviceMoved),
    ("Device.Retire", |_| Message::DeviceRetire),
    ("Device.PairingOutput", |_| Message::DevicePairingOutput),
    ("Device.PairingCleanup", |_| Message::DevicePairingCleanup),
    ("Device.Revoked", |_| Message::DeviceRevokedError),
    ("Device.LeaseExpired", |_| Message::DeviceLeaseExpiredError),
    ("Folder.InUse", |_| Message::FolderInUseError),
    ("Project.EditorInstall", |_| {
        Message::ProjectEditorInstallError
    }),
    ("Project.Plugin", |_| Message::ProjectPluginError),
    ("Project.SshSystem", |_| Message::ProjectSshSystemError),
    ("Project.Command", |_| Message::ProjectCommandError),
    ("Research.Command", |_| Message::ResearchTerminalHelp),
    ("Exec.Changed", |_| Message::CommandChanged),
    ("Exec.PreviewChanged", |_| Message::CommandChanged),
    ("Exec.Timeout", |_| Message::CommandTimeoutError),
    ("Permission.ExecApproval", |_| {
        Message::CommandApprovalRequired
    }),
    ("Search.Pattern", |_| Message::SearchPatternError),
    ("Budget.LegacyAttempt", |_| Message::BudgetLegacyAttempt),
    ("Model.GenerationTimeout", |_| {
        Message::ModelGenerationTimeoutError
    }),
    ("Model.OutputLimit", |_| Message::ModelOutputLimitError),
    ("Workflow.SignalConflict", |_| Message::WorkflowSignalError),
    ("Workflow.SignalKey", |_| Message::WorkflowSignalError),
    ("Workflow.SignalName", |_| Message::WorkflowSignalError),
    ("Workflow.SignalState", |_| Message::WorkflowSignalError),
    ("Workflow.WaitNotFound", |_| Message::WorkflowSignalError),
];
/// Text by fault domain, the first segment of a code, and fault class. A row
/// without a class holds for every class of its domain; a row without a
/// domain holds for every domain of its class.
const ScopeTexts: &[(Option<&str>, Option<FaultClass>, FaultText)] = &[
    (Some("Research"), Some(FaultClass::Unsupported), |_| {
        Message::ResearchUnsupported
    }),
    (Some("Hook"), Some(FaultClass::Unsupported), |_| {
        Message::HookUnsupported
    }),
    (Some("Mcp"), Some(FaultClass::Unsupported), |_| {
        Message::McpUnsupported
    }),
    (Some("Gateway"), Some(FaultClass::Unsupported), |_| {
        Message::GatewayUnsupported
    }),
    (Some("Memory"), Some(FaultClass::Unsupported), |_| {
        Message::SourceMemoryUnsupported
    }),
    (Some("Agent"), Some(FaultClass::Unsupported), |_| {
        Message::AgentUnsupported
    }),
    (Some("Trigger"), Some(FaultClass::Unsupported), |_| {
        Message::TriggerUnavailable
    }),
    (Some("Connection"), None, |Server| {
        Message::ConnectionError { Server }
    }),
    (Some("Auth"), None, |_| Message::AuthError),
    (Some("Config"), None, |_| Message::ConfigError),
    (Some("Prompt"), None, |_| Message::ConfigError),
    (Some("Binding"), None, |_| Message::ConfigError),
    (Some("Instance"), None, |_| Message::ConfigError),
    (Some("Snapshot"), None, |_| Message::ConfigError),
    (Some("PermissionRule"), None, |_| {
        Message::PermissionRuleError
    }),
    (Some("Permission"), None, |_| Message::PermissionError),
    (Some("Workspace"), None, |_| Message::PermissionError),
    (Some("Model"), None, |_| Message::ModelError),
    (Some("Call"), None, |_| Message::CallError),
    (Some("Controls"), None, |_| Message::ControlsError),
    (Some("Principal"), None, |_| Message::PrincipalError),
    (Some("Budget"), None, |_| Message::ModelError),
    (Some("Driver"), None, |_| Message::ModelError),
    (Some("Capability"), None, |_| Message::CapabilityError),
    (Some("Workflow"), None, |_| Message::WorkflowError),
    (Some("Storage"), None, |_| Message::StorageError),
    (Some("Artifact"), None, |_| Message::StorageError),
    (Some("Backup"), None, |_| Message::StorageError),
    (Some("Session"), None, |_| Message::SessionError),
    (Some("Run"), None, |_| Message::SessionError),
    (Some("Idempotency"), None, |_| Message::SessionError),
    (Some("Protocol"), None, |_| Message::ProtocolError),
    (Some("Events"), None, |_| Message::ProtocolError),
    (Some("Approval"), None, |_| Message::ApprovalError),
    (Some("Platform"), None, |_| Message::PlatformError),
    (Some("Worker"), None, |_| Message::WorkerError),
    (Some("Tool"), None, |_| Message::WorkerError),
    (Some("Task"), None, |_| Message::TaskError),
    (Some("Project"), None, |_| Message::ProjectError),
    (Some("Argument"), None, |_| Message::ArgumentError),
    (Some("File"), None, |_| Message::FileError),
    (Some("Research"), None, |_| Message::ResearchError),
    (Some("Hook"), None, |_| Message::HookError),
    (Some("Mcp"), None, |_| Message::McpError),
    (Some("Gateway"), None, |_| Message::GatewayError),
    (Some("Secret"), None, |_| Message::GatewayError),
    (Some("Memory"), None, |_| Message::SourceMemoryError),
    (Some("Agent"), None, |_| Message::AgentError),
    (Some("Compaction"), None, |_| Message::ErrorCompaction),
    (Some("Skill"), None, |_| Message::SkillCommandError),
    (Some("Cron"), None, |_| Message::CronError),
    (Some("Input"), None, |_| Message::InputError),
    (Some("Trigger"), None, |_| Message::TriggerError),
    (Some("RecipeEditor"), None, |_| Message::RecipeEditorInput),
    (None, Some(FaultClass::Unauthorized), |_| Message::AuthError),
    (None, Some(FaultClass::Forbidden), |_| {
        Message::PermissionError
    }),
    (None, Some(FaultClass::Internal), |_| Message::StorageError),
    (None, Some(FaultClass::Upstream), |_| Message::ModelError),
];
/// The text of the row with exactly this domain and class.
fn ScopeText(Domain: Option<&str>, Class: Option<&FaultClass>) -> Option<FaultText> {
    ScopeTexts
        .iter()
        .find(|Row| Row.0 == Domain && Row.1.as_ref() == Class)
        .map(|Row| Row.2)
}
/// A language tag in lower case, split into its primary language and its
/// script, written or implied. An environment locale such as `zh_TW.UTF-8`
/// reads as `zh-tw`; Chinese of Taiwan, Hong Kong and Macao is written in
/// Traditional characters, other Chinese in Simplified ones.
fn Subtags(Tag: &str) -> (String, String, Option<String>) {
    let Tag = Tag
        .split(['.', '@'])
        .next()
        .expect("split always yields at least one field")
        .replace('_', "-")
        .to_ascii_lowercase();
    let Parts: Vec<&str> = Tag.split('-').collect();
    let Primary = Parts[0].to_owned();
    let Script = Parts[1..]
        .iter()
        .find(|Part| Part.len() == 4)
        .map(|Part| (*Part).to_owned())
        .or_else(|| {
            (Primary == "zh").then(|| {
                if Parts[1..]
                    .iter()
                    .any(|Part| matches!(*Part, "tw" | "hk" | "mo"))
                {
                    "hant".to_owned()
                } else {
                    "hans".to_owned()
                }
            })
        });
    (Tag, Primary, Script)
}
/// The position of the language a language setting or an environment locale
/// selects: the same tag, else one of the same primary language and script,
/// else one of the same primary language, else the default language.
fn CatalogPosition(Language: &str) -> usize {
    let (Tag, Primary, Script) = Subtags(Language);
    let Candidates: Vec<_> = Languages
        .iter()
        .map(|Candidate| Subtags(Candidate))
        .collect();
    Candidates
        .iter()
        .position(|Candidate| Candidate.0 == Tag)
        .or_else(|| {
            Candidates.iter().position(|Candidate| {
                Candidate.1 == Primary && Script.is_some() && Candidate.2 == Script
            })
        })
        .or_else(|| {
            Candidates
                .iter()
                .position(|Candidate| Candidate.1 == Primary)
        })
        .unwrap_or(DefaultLanguagePosition)
}
pub fn Normalize(Language: &str) -> &'static str {
    Languages[CatalogPosition(Language)]
}
pub fn FormatDate(Value: &str) -> Result<String, String> {
    let Time = time::OffsetDateTime::parse(Value, &time::format_description::well_known::Rfc3339)
        .map_err(|Error| Error.to_string())?
        .to_offset(time::UtcOffset::UTC);
    Ok(format!(
        "{:04}-{:02}-{:02} {:02}:{:02} UTC",
        Time.year(),
        u8::from(Time.month()),
        Time.day(),
        Time.hour(),
        Time.minute()
    ))
}

pub use ArmillaryClientOrchestration::SessionLabels;
pub mod Triggers;
mod Waits;
pub use ArmillaryClientOrchestration::Workbench;
pub mod Worktrees;

#[cfg(test)]
mod ErrorText {
    use super::*;
    use Registry::DefaultLanguage;
    use Transport::Failure;
    fn Classed(Code: &str, Class: FaultClass) -> Failure {
        Failure {
            Class,
            ..Failure::New(Code, "")
        }
    }
    #[test]
    fn RuntimeFaultCodesHaveTheirOwnTextInEveryLanguage() {
        for Language in Languages {
            let Locale = Locale::New(Language);
            let Text = |Code: &str| Locale.Error(&Failure::New(Code, ""), "");
            assert_eq!(Text("Task.Panic"), Locale.T(Message::TaskError));
            assert_eq!(Text("Task.Aborted"), Locale.T(Message::TaskError));
            assert_eq!(
                Text("Model.GenerationTimeout"),
                Locale.T(Message::ModelGenerationTimeoutError)
            );
            assert_ne!(Text("Model.GenerationTimeout"), Text("Model.Http"));
            assert_eq!(Text("Model.Http"), Locale.T(Message::ModelError));
            assert_eq!(
                Text("Run.InvalidTransition"),
                Locale.T(Message::SessionError)
            );
            assert_eq!(Text("Artifact.Corrupt"), Locale.T(Message::StorageError));
            assert_eq!(Text("Storage.Db"), Locale.T(Message::StorageError));
            assert_eq!(Text("Auth.Required"), Locale.T(Message::AuthError));
            assert_eq!(Text("Config.Intervals"), Locale.T(Message::ConfigError));
            assert_eq!(Text("Agent.Busy"), Locale.T(Message::AgentError));
            for Row in CodeText {
                assert_eq!(Text(Row.0), Locale.T((Row.1)("")));
            }
        }
    }
    #[test]
    fn TextFollowsCodeThenDomainInClassThenDomainThenClass() {
        let Locale = Locale::New(DefaultLanguage);
        let Unknown = |Code: &str| Locale.T(Message::UnknownError { Code });
        // A code without text of its own takes the text of its domain.
        for (Code, Phrase) in [
            ("Research.Future", Message::ResearchError),
            ("Platform.Future", Message::PlatformError),
            ("Mcp.Future", Message::McpError),
            ("Gateway.Future", Message::GatewayError),
            ("Secret.Future", Message::GatewayError),
            ("Memory.Future", Message::SourceMemoryError),
            ("Agent.Future", Message::AgentError),
            ("Cron.Future", Message::CronError),
            ("Input.Future", Message::InputError),
            ("Trigger.Future", Message::TriggerError),
            ("Skill.Future", Message::SkillCommandError),
            ("Compaction.Future", Message::ErrorCompaction),
            ("Workflow.SignalFuture", Message::WorkflowError),
            ("RecipeEditor.Future", Message::RecipeEditorInput),
            ("Argument.Future", Message::ArgumentError),
            ("Events.ResetRequired", Message::ProtocolError),
        ] {
            assert_eq!(
                Locale.Error(&Failure::New(Code, ""), "Host"),
                Locale.T(Phrase),
                "{Code}"
            );
        }
        // The class narrows the text of a domain that has a row for it.
        for (Code, Phrase) in [
            ("Research.Future", Message::ResearchUnsupported),
            ("Mcp.Future", Message::McpUnsupported),
            ("Gateway.Future", Message::GatewayUnsupported),
            ("Memory.Future", Message::SourceMemoryUnsupported),
            ("Agent.Future", Message::AgentUnsupported),
            ("Trigger.Unavailable", Message::TriggerUnavailable),
            ("Cron.Unavailable", Message::CronError),
        ] {
            assert_eq!(
                Locale.Error(&Classed(Code, FaultClass::Unsupported), ""),
                Locale.T(Phrase),
                "{Code}"
            );
        }
        assert_eq!(
            Locale.Error(&Failure::Unsupported("Research.Unsupported", ""), ""),
            Locale.T(Message::ResearchUnsupported)
        );
        // A domain without text takes the text of the class the Host sent.
        assert_eq!(
            Locale.Error(&Classed("Future.Refused", FaultClass::Forbidden), ""),
            Locale.T(Message::PermissionError)
        );
        assert_eq!(
            Locale.Error(&Classed("Future.Upstream", FaultClass::Upstream), ""),
            Locale.T(Message::ModelError)
        );
        // Neither domain nor class has text: the code is the diagnostic.
        for Code in ["Future.Refused", "Request.TooLarge", "Undotted"] {
            assert_eq!(Locale.Error(&Failure::New(Code, ""), "Host"), Unknown(Code));
        }
        // An exact code keeps its text in any class.
        assert_eq!(
            Locale.Error(&Classed("Research.Command", FaultClass::Internal), ""),
            Locale.T(Message::ResearchTerminalHelp)
        );
        for Code in Transport::ConnectionFaults {
            assert_eq!(
                Locale.Error(&Failure::New(Code, ""), "Host"),
                Locale.T(Message::ConnectionError { Server: "Host" })
            );
        }
    }
    #[test]
    fn EveryFaultRowIsReachableAndHasTextInEveryLanguage() {
        for (Index, Row) in CodeText.iter().enumerate() {
            assert!(
                CodeText[..Index].iter().all(|Earlier| Earlier.0 != Row.0),
                "{}",
                Row.0
            );
        }
        for (Index, Row) in ScopeTexts.iter().enumerate() {
            assert!(Row.0.is_some() || Row.1.is_some());
            assert!(
                ScopeTexts[..Index]
                    .iter()
                    .all(|Earlier| (Earlier.0, &Earlier.1) != (Row.0, &Row.1)),
                "{:?} {:?}",
                Row.0,
                Row.1
            );
        }
        for Language in Languages {
            let Locale = Locale::New(Language);
            for Text in CodeText
                .iter()
                .map(|Row| Row.1)
                .chain(ScopeTexts.iter().map(|Row| Row.2))
            {
                assert!(!Locale.T(Text("Host")).is_empty());
            }
        }
    }
    #[test]
    fn LanguageMenuKeepsNamesAndTagsTogether() {
        let Order = [
            "zh-Hans", "zh-Hant", "en", "ja", "fr", "de", "es", "pt-BR", "pt-PT", "it", "ru", "el",
            "la", "qya",
        ];
        assert!(Languages.starts_with(&Order));
        assert_eq!(Registry::LanguageNames[1], "繁體中文");
        for (Tag, Name) in Languages.iter().zip(Registry::LanguageNames) {
            assert_eq!(Locale::New(Tag).T(Message::LanguageName), Name);
        }
        assert_eq!(Normalize("pt"), "pt-BR");
        assert_eq!(Normalize("pt_PT.UTF-8"), "pt-PT");
        assert_eq!(Normalize("pt_BR.UTF-8"), "pt-BR");
        assert_eq!(Normalize("qya-Teng"), "qya");
        assert_eq!(Languages[DefaultLanguagePosition], "en");
    }
    #[test]
    fn EveryRegistryLanguageHasItsCatalogAndEnvironmentLocalesSelectIt() {
        for (Index, Language) in Languages.iter().enumerate() {
            assert!(!ArmillaryClientCore::Languages::Catalogs[Index].is_empty());
            assert_eq!(Locale::New(Language).Language, *Language);
            assert_eq!(Normalize(&Language.to_uppercase()), *Language);
        }
        for (Value, Language) in [
            ("zh_CN.UTF-8", "zh-Hans"),
            ("zh", "zh-Hans"),
            ("la_VA", "la"),
            ("la-VA", "la"),
            ("en_US.UTF-8", "en"),
            ("C", DefaultLanguage),
            ("Lat", DefaultLanguage),
            ("", DefaultLanguage),
        ] {
            assert_eq!(Normalize(Value), Language, "{Value}");
        }
    }
}
