//! Durable client intent. A transport failure never creates a replacement key.
use crate::{
    Ports::{ClientPort, Command, SessionCommand},
    Transport::{Failure, Result},
};
use ArmillaryProtocol::{RunRequest, SessionCronRequest, SessionInputRequest, ValidateDocument};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

/// The IANA zone this client reports with an input: an IANA name in `TZ`, else
/// the zone the system is set to.
pub fn ClientTimeZone() -> Option<String> {
    let Named = std::env::var("TZ").ok().and_then(|Value| {
        let Value = Value.trim_start_matches(':');
        let Name = Value
            .rsplit_once("zoneinfo/")
            .map_or(Value, |(_, Name)| Name);
        (Name.contains('/') || Name == "UTC").then(|| Name.to_owned())
    });
    Named
        .or_else(|| iana_time_zone::get_timezone().ok())
        .filter(|Name| (1..=64).contains(&Name.len()))
}

pub fn BashScript(Input: &str) -> Option<&str> {
    Input
        .trim_start()
        .strip_prefix('!')
        .filter(|Script| Script.starts_with(char::is_whitespace))
        .map(str::trim_start)
}

pub fn RunRequest(
    Input: String,
    AttemptOf: Option<String>,
    Snapshot: Option<&Value>,
) -> Result<RunRequest> {
    let Prior = AttemptOf.as_ref().and_then(|Id| {
        Snapshot?["Runs"]
            .as_array()?
            .iter()
            .find(|Run| Run["Id"] == *Id)
    });
    let PriorCompaction = Prior.and_then(|Run| Run.get("Compaction"));
    let Trimmed = Input.trim();
    let Manual = Trimmed
        .strip_prefix("/compact")
        .filter(|Tail| Tail.is_empty() || Tail.starts_with(char::is_whitespace));
    if PriorCompaction.is_some() || Manual.is_some() {
        let Compaction = if let Some(Value) = PriorCompaction {
            serde_json::from_value(Value.clone())
                .map_err(|Error| Failure::New("Protocol.Invalid", Error.to_string()))?
        } else {
            ArmillaryProtocol::CompactionRequest {
                Origin: None,
                Reuse: None,
                Instructions: Manual
                    .map(str::trim)
                    .filter(|Text| !Text.is_empty())
                    .map(str::to_owned),
            }
        };
        return Ok(RunRequest {
            TimeZone: ClientTimeZone(),
            Driven: None,
            CompactionWindow: None,
            Controls: None,
            Input: "/compact".into(),
            Compaction: Some(Compaction),
            AttemptOf,
            Workflow: None,
            Skill: None,
            Attachments: None,
        });
    }
    let Bash = BashScript(&Input)
        .map(|Script| {
            if Script.trim().is_empty() {
                return Err(Failure::New(
                    "Request.Invalid",
                    "Bash mode requires a script",
                ));
            }
            if Snapshot
                .and_then(|Snapshot| Snapshot["ConfigSnapshot"]["WorkflowDefinitions"].get("bash"))
                .is_none()
            {
                return Err(Failure::New(
                    "Workflow.Input",
                    "This Session has no pinned bash workflow",
                ));
            }
            Ok(ArmillaryProtocol::WorkflowRunInput {
                ConfirmationDigest: None,
                Candidate: None,
                Workflow: "bash".into(),
                Input: serde_json::json!({"script":Script}),
            })
        })
        .transpose()?;
    let (Input, Skill) = crate::SkillInput::Input(Input, Snapshot)?;
    let Workflow = AttemptOf
        .as_ref()
        .and_then(|Id| {
            Snapshot?["Runs"]
                .as_array()?
                .iter()
                .find(|Run| Run["Id"] == *Id)
        })
        .and_then(|Run| Run.get("Workflow"))
        .map(|Value| {
            serde_json::from_value(Value.clone())
                .map_err(|Error| Failure::New("Protocol.Invalid", Error.to_string()))
        })
        .transpose()?;
    Ok(RunRequest {
        TimeZone: ClientTimeZone(),
        Driven: None,
        CompactionWindow: None,
        // A retry keeps the control values of the Run it replaces.
        Controls: Prior
            .and_then(|Run| Run.get("Controls"))
            .map(|Controls| {
                serde_json::from_value(Controls.clone())
                    .map_err(|_| Failure::New("Protocol.Invalid", "Invalid prior control values"))
            })
            .transpose()?,
        Compaction: None,
        Skill,
        Input,
        AttemptOf,
        Workflow: Bash.or(Workflow),
        Attachments: None,
    })
}

/// Share the proven durable-intent mechanics; only request/receipt and routing vary.
pub trait SubmissionRequest: Serialize + serde::de::DeserializeOwned + Clone + PartialEq {
    const Schema: &'static str;
    const Receipt: &'static str;
    /// An effect may precede even an explicit rejection of its acknowledgement.
    const RetainRejected: bool = false;
    const MaxPendingBytes: u64 = u64::MAX;
    fn DecodeRequest(Value: Value) -> Result<Self> {
        let Request: Self = serde_json::from_value(Value).map_err(Storage)?;
        Request.ValidateRequest()?;
        Ok(Request)
    }
    fn Command(&self, Session: String, Key: String) -> Command;
    fn ValidateRequest(&self) -> Result<()> {
        ValidateDocument(Self::Schema, &serde_json::to_value(self).map_err(Storage)?)
            .map_err(|Error| Failure::New("Argument.Request", Error))
    }
    /// Specialized receipts may omit Session IDs (Agent acceptances bind a digest).
    fn CustomReceipt(&self, _Value: &Value, _Session: &str) -> Result<bool> {
        Ok(false)
    }
}
impl SubmissionRequest for RunRequest {
    const Schema: &'static str = "RunRequest";
    const Receipt: &'static str = "RunView";
    fn Command(&self, Session: String, Key: String) -> Command {
        Command::Session(SessionCommand::Start {
            Session,
            Key,
            Request: Box::new(self.clone()),
        })
    }
}
impl SubmissionRequest for SessionInputRequest {
    const Schema: &'static str = "SessionInputRequest";
    const Receipt: &'static str = "SessionInput";
    fn Command(&self, Session: String, Key: String) -> Command {
        Command::Input(crate::Ports::InputCommand::Enqueue {
            Session,
            Key,
            Request: self.clone(),
        })
    }
}
impl SubmissionRequest for SessionCronRequest {
    const Schema: &'static str = "SessionCronRequest";
    const Receipt: &'static str = "SessionCronView";
    fn Command(&self, Session: String, Key: String) -> Command {
        Command::Cron(crate::Ports::CronCommand::Create {
            Session,
            Key,
            Request: self.clone(),
        })
    }
}
pub type CronSubmission = DurableSubmission<SessionCronRequest>;
pub fn CronDirectory() -> Result<PathBuf> {
    Ok(StateDirectory()?.join("crons"))
}
pub type Submission = DurableSubmission<RunRequest>;
pub type InputSubmission = DurableSubmission<SessionInputRequest>;
pub fn InputDirectory() -> Result<PathBuf> {
    Ok(StateDirectory()?.join("inputs"))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pending<R = RunRequest> {
    pub SchemaVersion: u32,
    pub Scope: String,
    pub Session: String,
    pub Key: String,
    pub Request: R,
    pub Attempts: u32,
}
pub struct DurableSubmission<R> {
    _Request: std::marker::PhantomData<R>,
    Path: PathBuf,
    Scope: String,
    Session: String,
    _Lock: File,
}
impl<R> Drop for DurableSubmission<R> {
    fn drop(&mut self) {
        // Explicitly release ownership before close: another thread may have
        // forked a child that still holds this file until exec closes it. An
        // unlock that fails leaves the lock to the close that follows.
        if self._Lock.unlock().is_err() {
            crate::Diagnostic(format_args!("Submission lock release failed"));
        }
    }
}
fn Storage(Error: impl std::fmt::Display) -> Failure {
    Failure::New("Submission.Storage", Error.to_string())
}
/// The directory of durable submissions.
pub fn StateDirectory() -> Result<PathBuf> {
    Ok(crate::Profile::StateHome()?.join("submissions"))
}
impl<R: SubmissionRequest> DurableSubmission<R> {
    pub fn Open(Directory: &Path, Scope: &str, Session: &str) -> Result<Self> {
        crate::Platform::PrivateDirectory(Directory).map_err(Storage)?;
        let Scope = Scope.to_string();
        let Name = format!("{:x}", Sha256::digest(format!("{Scope}\0{Session}")));
        let mut Options = crate::Platform::PrivateFile();
        Options.read(true).create(true).truncate(false);
        let Lock = Options
            .open(Directory.join(format!("{Name}.lock")))
            .map_err(Storage)?;
        Lock.try_lock().map_err(|_| {
            Failure::New(
                "Submission.Busy",
                "Another process is submitting to this session",
            )
        })?;
        Ok(Self {
            _Request: std::marker::PhantomData,
            Path: Directory.join(format!("{Name}.json")),
            Scope,
            Session: Session.into(),
            _Lock: Lock,
        })
    }
    pub fn Pending(&self) -> Result<Option<Pending<R>>> {
        let File = match File::open(&self.Path) {
            Ok(File) => File,
            Err(Error) if Error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(Error) => return Err(Storage(Error)),
        };
        let mut Bytes = Vec::new();
        File.take(R::MaxPendingBytes.saturating_add(1))
            .read_to_end(&mut Bytes)
            .map_err(Storage)?;
        if Bytes.len() as u64 > R::MaxPendingBytes {
            return Err(Storage("Pending intent exceeds its byte limit"));
        }
        let Pending: Pending<Value> = serde_json::from_slice(&Bytes).map_err(Storage)?;
        if Pending.SchemaVersion != 1
            || Pending.Scope != self.Scope
            || Pending.Session != self.Session
            || Pending.Key.is_empty()
            || Pending.Key.len() > 128
            || !Pending.Key.bytes().all(|Byte| Byte.is_ascii_graphic())
        {
            return Err(Storage("Invalid pending submission identity"));
        }
        Ok(Some(Pending {
            SchemaVersion: Pending.SchemaVersion,
            Scope: Pending.Scope,
            Session: Pending.Session,
            Key: Pending.Key,
            Attempts: Pending.Attempts,
            Request: R::DecodeRequest(Pending.Request)?,
        }))
    }
    pub fn Prepare(&self, Request: R, Key: Option<String>) -> Result<Pending<R>> {
        Request.ValidateRequest()?;
        if let Some(Saved) = self.Pending()? {
            if Saved.Request != Request || Key.as_ref().is_some_and(|Key| Key != &Saved.Key) {
                return Err(Failure::New(
                    "Submission.Pending",
                    "An uncertain request exists; inspect pending and retry-submission first",
                ));
            }
            return Ok(Saved);
        }
        let Pending = Pending {
            SchemaVersion: 1,
            Scope: self.Scope.clone(),
            Session: self.Session.clone(),
            // A submission the caller gives no key gets a fresh one, kept with it.
            Key: match Key {
                Some(Explicit) => Explicit,
                // Only a new submission needs a generated idempotency key.
                None => uuid::Uuid::new_v4().to_string(),
            },
            Request,
            Attempts: 0,
        };
        if Pending.Key.is_empty()
            || Pending.Key.len() > 128
            || !Pending.Key.bytes().all(|Byte| Byte.is_ascii_graphic())
        {
            return Err(Failure::New("Argument.Key", "Invalid idempotency key"));
        }
        self.Save(&Pending)?;
        Ok(Pending)
    }
    fn Save(&self, Pending: &Pending<R>) -> Result<()> {
        let Bytes = serde_json::to_vec(Pending).map_err(Storage)?;
        if Bytes.len() as u64 > R::MaxPendingBytes {
            return Err(Storage("Pending intent exceeds its byte limit"));
        }
        crate::Durable::ReplaceFile(&self.Path, &Bytes).map_err(Storage)
    }
    fn SyncDirectory(&self) -> Result<()> {
        crate::Durable::SyncDirectory(self.Path.parent().expect("State directory")).map_err(Storage)
    }
    pub fn Confirmed(&self) -> Result<()> {
        fs::remove_file(&self.Path).map_err(Storage)?;
        self.SyncDirectory()
    }
    fn Begin(&self, Pending: &Pending<R>) -> Result<Pending<R>> {
        let mut Stored = self
            .Pending()?
            .ok_or_else(|| Failure::New("Submission.Empty", "No persisted submission"))?;
        if Stored.Key != Pending.Key
            || Stored.Request != Pending.Request
            || Stored.Session != Pending.Session
            || Stored.Scope != Pending.Scope
        {
            return Err(Failure::New(
                "Submission.Pending",
                "Submission differs from persisted intent",
            ));
        }
        let Pending = &mut Stored;
        Pending.Attempts = Pending
            .Attempts
            .checked_add(1)
            .ok_or_else(|| Storage("Submission attempt limit"))?;
        self.Save(Pending)?;
        Ok(Stored)
    }
    pub async fn Submit(&self, Client: &ClientPort, Pending: &Pending<R>) -> Result<Value> {
        let Pending = self.Begin(Pending)?;
        let Result = Client
            .Request(
                Pending
                    .Request
                    .Command(Pending.Session.clone(), Pending.Key.clone()),
            )
            .await;
        self.Finish(&Pending, Result)
    }
    /// Keep the lease while moving journal I/O and receipt parsing off the executor.
    pub async fn SubmitOwned(self, Client: &ClientPort, Pending: Pending<R>) -> Result<Value>
    where
        R: Send + 'static,
    {
        let (Submission, Pending) = tokio::task::spawn_blocking(move || {
            let Pending = self.Begin(&Pending)?;
            Ok::<_, Failure>((self, Pending))
        })
        .await
        .map_err(Storage)??;
        let Result = Client
            .Request(
                Pending
                    .Request
                    .Command(Pending.Session.clone(), Pending.Key.clone()),
            )
            .await;
        tokio::task::spawn_blocking(move || Submission.Finish(&Pending, Result))
            .await
            .map_err(Storage)?
    }
    fn Finish(&self, Pending: &Pending<R>, Result: Result<Value>) -> Result<Value> {
        let Value = match Result {
            Ok(Value) => Value,
            Err(Error) => {
                if !R::RetainRejected && Error.Rejected && Pending.Attempts == 1 {
                    self.Confirmed()?;
                }
                return Err(Error);
            }
        };
        if Pending.Request.CustomReceipt(&Value, &Pending.Session)? {
            self.Confirmed()?;
            return Ok(Value);
        }
        ValidateDocument(R::Receipt, &Value)
            .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
        if Value["SessionId"] != Pending.Session {
            return Err(Failure::New(
                "Protocol.Identity",
                "Receipt belongs to another session",
            ));
        }
        if R::Schema == "RunRequest" {
            let Body = serde_json::to_value(&Pending.Request).map_err(Storage)?;
            for Selector in ["Skill", "Workflow", "Compaction", "Controls"] {
                if Value[Selector] != Body[Selector] {
                    return Err(Failure::New(
                        "Protocol.Identity",
                        "Receipt operation differs from submitted intent",
                    ));
                }
            }
        }
        if R::Schema != "RunRequest"
            && Value["Request"] != serde_json::to_value(&Pending.Request).map_err(Storage)?
        {
            return Err(Failure::New(
                "Protocol.Identity",
                "Receipt differs from submitted request",
            ));
        }
        self.Confirmed()?;
        Ok(Value)
    }
}

impl SubmissionRequest for crate::Ports::AgentMutation {
    const Schema: &'static str = "AgentMutation";
    const Receipt: &'static str = "AgentAcceptance";
    fn Command(&self, Session: String, Key: String) -> Command {
        Command::Agent(Box::new(crate::Ports::AgentCommand::Mutate {
            Session,
            Key,
            Mutation: self.clone(),
        }))
    }
    fn ValidateRequest(&self) -> Result<()> {
        self.Validate()
    }
    fn CustomReceipt(&self, Value: &Value, Session: &str) -> Result<bool> {
        self.Receipt(Value, Session)?;
        Ok(true)
    }
}
