//! Durable client intent. A transport failure never creates a replacement key.
use crate::{
    ports::{ClientPort, Command, SessionCommand},
    transport::{Failure, Result},
};
use armillaryProtocol::{RunRequest, SessionCronRequest, SessionInputRequest, validate};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::Read,
    path::{Path, PathBuf},
};

pub fn bashScript(input: &str) -> Option<&str> {
    input
        .trim_start()
        .strip_prefix('!')
        .filter(|script| script.starts_with(char::is_whitespace))
        .map(str::trim_start)
}

pub fn runRequest(
    input: String,
    attemptOf: Option<String>,
    snapshot: Option<&Value>,
) -> Result<RunRequest> {
    let prior = attemptOf.as_ref().and_then(|id| {
        snapshot?["runs"]
            .as_array()?
            .iter()
            .find(|run| run["id"] == *id)
    });
    let priorCompaction = prior.and_then(|run| run.get("compaction"));
    let trimmed = input.trim();
    let manual = trimmed
        .strip_prefix("/compact")
        .filter(|tail| tail.is_empty() || tail.starts_with(char::is_whitespace));
    if priorCompaction.is_some() || manual.is_some() {
        let compaction = if let Some(value) = priorCompaction {
            serde_json::from_value(value.clone())
                .map_err(|error| Failure::new("protocol.invalid", error.to_string()))?
        } else {
            armillaryProtocol::CompactionRequest {
                origin: None,
                reuse: None,
                instructions: manual
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                    .map(str::to_owned),
            }
        };
        return Ok(RunRequest {
            compactionWindow: None,
            controls: None,
            input: "/compact".into(),
            compaction: Some(compaction),
            attemptOf,
            workflow: None,
            skill: None,
            attachments: None,
        });
    }
    let bash = bashScript(&input)
        .map(|script| {
            if script.trim().is_empty() {
                return Err(Failure::new(
                    "request.invalid",
                    "Bash mode requires a script",
                ));
            }
            if snapshot
                .and_then(|snapshot| snapshot["configSnapshot"]["workflowDefinitions"].get("bash"))
                .is_none()
            {
                return Err(Failure::new(
                    "workflow.input",
                    "This Session has no pinned bash workflow",
                ));
            }
            Ok(armillaryProtocol::WorkflowRunInput {
                    confirmationDigest: None,
                candidate: None,
                workflow: "bash".into(),
                input: serde_json::json!({"script":script}),
            })
        })
        .transpose()?;
    let (input, skill) = crate::skills::input(input, snapshot)?;
    let workflow = attemptOf
        .as_ref()
        .and_then(|id| {
            snapshot?["runs"]
                .as_array()?
                .iter()
                .find(|run| run["id"] == *id)
        })
        .and_then(|run| run.get("workflow"))
        .map(|value| {
            serde_json::from_value(value.clone())
                .map_err(|error| Failure::new("protocol.invalid", error.to_string()))
        })
        .transpose()?;
    Ok(RunRequest {
        compactionWindow: None,
        // A retry keeps the control values of the Run it replaces.
        controls: prior
            .and_then(|run| run.get("controls"))
            .map(|controls| {
                serde_json::from_value(controls.clone())
                    .map_err(|_| Failure::new("protocol.invalid", "Invalid prior control values"))
            })
            .transpose()?,
        compaction: None,
        skill,
        input,
        attemptOf,
        workflow: bash.or(workflow),
        attachments: None,
    })
}

/// Share the proven durable-intent mechanics; only request/receipt and routing vary.
pub trait SubmissionRequest: Serialize + serde::de::DeserializeOwned + Clone + PartialEq {
    const SCHEMA: &'static str;
    const RECEIPT: &'static str;
    /// An effect may precede even an explicit rejection of its acknowledgement.
    const RETAIN_REJECTED: bool = false;
    const MAX_PENDING_BYTES: u64 = u64::MAX;
    fn decodeRequest(value: Value) -> Result<Self> {
        let request: Self = serde_json::from_value(value).map_err(storage)?;
        request.validateRequest()?;
        Ok(request)
    }
    fn command(&self, session: String, key: String) -> Command;
    fn validateRequest(&self) -> Result<()> {
        validate(Self::SCHEMA, &serde_json::to_value(self).map_err(storage)?)
            .map_err(|error| Failure::new("argument.request", error))
    }
    /// Specialized receipts may omit Session IDs (Agent acceptances bind a digest).
    fn customReceipt(&self, _value: &Value, _session: &str) -> Result<bool> {
        Ok(false)
    }
}
impl SubmissionRequest for RunRequest {
    const SCHEMA: &'static str = "RunRequest";
    const RECEIPT: &'static str = "RunView";
    fn command(&self, session: String, key: String) -> Command {
        Command::Session(SessionCommand::Start {
            session,
            key,
            request: Box::new(self.clone()),
        })
    }
}
impl SubmissionRequest for SessionInputRequest {
    const SCHEMA: &'static str = "SessionInputRequest";
    const RECEIPT: &'static str = "SessionInput";
    fn command(&self, session: String, key: String) -> Command {
        Command::Input(crate::ports::InputCommand::Enqueue {
            session,
            key,
            request: self.clone(),
        })
    }
}
impl SubmissionRequest for SessionCronRequest {
    const SCHEMA: &'static str = "SessionCronRequest";
    const RECEIPT: &'static str = "SessionCronView";
    fn command(&self, session: String, key: String) -> Command {
        Command::Cron(crate::ports::CronCommand::Create {
            session,
            key,
            request: self.clone(),
        })
    }
}
pub type CronSubmission = DurableSubmission<SessionCronRequest>;
pub fn cronDirectory() -> Result<PathBuf> {
    Ok(stateDirectory()?.join("crons"))
}
pub type Submission = DurableSubmission<RunRequest>;
pub type InputSubmission = DurableSubmission<SessionInputRequest>;
pub fn inputDirectory() -> Result<PathBuf> {
    Ok(stateDirectory()?.join("inputs"))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Pending<R = RunRequest> {
    pub schemaVersion: u32,
    pub scope: String,
    pub session: String,
    pub key: String,
    pub request: R,
    pub attempts: u32,
}
pub struct DurableSubmission<R> {
    _request: std::marker::PhantomData<R>,
    path: PathBuf,
    scope: String,
    session: String,
    _lock: File,
}
impl<R> Drop for DurableSubmission<R> {
    fn drop(&mut self) {
        // Explicitly release ownership before close: another thread may have
        // forked a child that still holds this file until exec closes it. An
        // unlock that fails leaves the lock to the close that follows.
        let _ = self._lock.unlock();
    }
}
fn storage(error: impl std::fmt::Display) -> Failure {
    Failure::new("submission.storage", error.to_string())
}
/// The directory of durable submissions.
pub fn stateDirectory() -> Result<PathBuf> {
    Ok(super::state::stateHome()?.join("submissions"))
}
impl<R: SubmissionRequest> DurableSubmission<R> {
    pub fn open(directory: &Path, scope: &str, session: &str) -> Result<Self> {
        fs::create_dir_all(directory).map_err(storage)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(directory, fs::Permissions::from_mode(0o700)).map_err(storage)?;
        }
        let scope = scope.to_string();
        let name = format!("{:x}", Sha256::digest(format!("{scope}\0{session}")));
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let lock = options
            .open(directory.join(format!("{name}.lock")))
            .map_err(storage)?;
        lock.try_lock().map_err(|_| {
            Failure::new(
                "submission.busy",
                "Another process is submitting to this session",
            )
        })?;
        Ok(Self {
            _request: std::marker::PhantomData,
            path: directory.join(format!("{name}.json")),
            scope,
            session: session.into(),
            _lock: lock,
        })
    }
    pub fn pending(&self) -> Result<Option<Pending<R>>> {
        let file = match File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(storage(error)),
        };
        let mut bytes = Vec::new();
        file.take(R::MAX_PENDING_BYTES.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(storage)?;
        if bytes.len() as u64 > R::MAX_PENDING_BYTES {
            return Err(storage("Pending intent exceeds its byte limit"));
        }
        let pending: Pending<Value> = serde_json::from_slice(&bytes).map_err(storage)?;
        if pending.schemaVersion != 1
            || pending.scope != self.scope
            || pending.session != self.session
            || pending.key.is_empty()
            || pending.key.len() > 128
            || !pending.key.bytes().all(|byte| byte.is_ascii_graphic())
        {
            return Err(storage("Invalid pending submission identity"));
        }
        Ok(Some(Pending {
            schemaVersion: pending.schemaVersion,
            scope: pending.scope,
            session: pending.session,
            key: pending.key,
            attempts: pending.attempts,
            request: R::decodeRequest(pending.request)?,
        }))
    }
    pub fn prepare(&self, request: R, key: Option<String>) -> Result<Pending<R>> {
        request.validateRequest()?;
        if let Some(saved) = self.pending()? {
            if saved.request != request || key.as_ref().is_some_and(|key| key != &saved.key) {
                return Err(Failure::new(
                    "submission.pending",
                    "An uncertain request exists; inspect pending and retry-submission first",
                ));
            }
            return Ok(saved);
        }
        let pending = Pending {
            schemaVersion: 1,
            scope: self.scope.clone(),
            session: self.session.clone(),
            // A submission the caller gives no key gets a fresh one, kept with it.
            key: key.unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
            request,
            attempts: 0,
        };
        if pending.key.is_empty()
            || pending.key.len() > 128
            || !pending.key.bytes().all(|byte| byte.is_ascii_graphic())
        {
            return Err(Failure::new("argument.key", "Invalid idempotency key"));
        }
        self.save(&pending)?;
        Ok(pending)
    }
    fn save(&self, pending: &Pending<R>) -> Result<()> {
        let bytes = serde_json::to_vec(pending).map_err(storage)?;
        if bytes.len() as u64 > R::MAX_PENDING_BYTES {
            return Err(storage("Pending intent exceeds its byte limit"));
        }
        crate::durable::replace(&self.path, &bytes).map_err(storage)
    }
    fn syncDirectory(&self) -> Result<()> {
        crate::durable::syncDirectory(self.path.parent().expect("State directory")).map_err(storage)
    }
    pub fn confirmed(&self) -> Result<()> {
        fs::remove_file(&self.path).map_err(storage)?;
        self.syncDirectory()
    }
    fn begin(&self, pending: &Pending<R>) -> Result<Pending<R>> {
        let mut stored = self
            .pending()?
            .ok_or_else(|| Failure::new("submission.empty", "No persisted submission"))?;
        if stored.key != pending.key
            || stored.request != pending.request
            || stored.session != pending.session
            || stored.scope != pending.scope
        {
            return Err(Failure::new(
                "submission.pending",
                "Submission differs from persisted intent",
            ));
        }
        let pending = &mut stored;
        pending.attempts = pending
            .attempts
            .checked_add(1)
            .ok_or_else(|| storage("Submission attempt limit"))?;
        self.save(pending)?;
        Ok(stored)
    }
    pub async fn submit(&self, client: &ClientPort, pending: &Pending<R>) -> Result<Value> {
        let pending = self.begin(pending)?;
        let result = client
            .request(
                pending
                    .request
                    .command(pending.session.clone(), pending.key.clone()),
            )
            .await;
        self.finish(&pending, result)
    }
    /// Keep the lease while moving journal I/O and receipt parsing off the executor.
    pub async fn submitOwned(self, client: &ClientPort, pending: Pending<R>) -> Result<Value>
    where
        R: Send + 'static,
    {
        let (submission, pending) = tokio::task::spawn_blocking(move || {
            let pending = self.begin(&pending)?;
            Ok::<_, Failure>((self, pending))
        })
        .await
        .map_err(storage)??;
        let result = client
            .request(
                pending
                    .request
                    .command(pending.session.clone(), pending.key.clone()),
            )
            .await;
        tokio::task::spawn_blocking(move || submission.finish(&pending, result))
            .await
            .map_err(storage)?
    }
    fn finish(&self, pending: &Pending<R>, result: Result<Value>) -> Result<Value> {
        let value = match result {
            Ok(value) => value,
            Err(error) => {
                if !R::RETAIN_REJECTED && error.rejected && pending.attempts == 1 {
                    self.confirmed()?;
                }
                return Err(error);
            }
        };
        if pending.request.customReceipt(&value, &pending.session)? {
            self.confirmed()?;
            return Ok(value);
        }
        validate(R::RECEIPT, &value).map_err(|error| Failure::new("protocol.invalid", error))?;
        if value["sessionId"] != pending.session {
            return Err(Failure::new(
                "protocol.identity",
                "Receipt belongs to another session",
            ));
        }
        if R::SCHEMA == "RunRequest" {
            let body = serde_json::to_value(&pending.request).map_err(storage)?;
            for selector in ["skill", "workflow", "compaction", "controls"] {
                if value[selector] != body[selector] {
                    return Err(Failure::new(
                        "protocol.identity",
                        "Receipt operation differs from submitted intent",
                    ));
                }
            }
        }
        if R::SCHEMA != "RunRequest"
            && value["request"] != serde_json::to_value(&pending.request).map_err(storage)?
        {
            return Err(Failure::new(
                "protocol.identity",
                "Receipt differs from submitted request",
            ));
        }
        self.confirmed()?;
        Ok(value)
    }
}

#[cfg(test)]
mod compactionTests {
    use super::*;
    use serde_json::json;
    #[test]
    fn compactionIntentIsDurableAndRetriesPreserveTheOriginalSelector() {
        let empty = json!({});
        let request = runRequest("/compact Keep paths".into(), None, Some(&empty)).unwrap();
        assert_eq!(request.input, "/compact");
        assert_eq!(
            request.compaction.as_ref().unwrap().instructions.as_deref(),
            Some("Keep paths")
        );
        assert_eq!(crate::context::draft(&request), "/compact Keep paths");
        let literal = runRequest("//compact literal".into(), None, Some(&empty)).unwrap();
        assert!(literal.compaction.is_none());
        assert_eq!(literal.input, "/compact literal");
        let snapshot = json!({"runs":[{"id":"r","compaction":{"instructions":"original"}}]});
        let retry = runRequest("edited".into(), Some("r".into()), Some(&snapshot)).unwrap();
        assert_eq!(
            retry.compaction.unwrap().instructions.as_deref(),
            Some("original")
        );
        let dir = tempfile::tempdir().unwrap();
        {
            let submission = Submission::open(dir.path(), "host", "s").unwrap();
            submission
                .prepare(request.clone(), Some("key".into()))
                .unwrap();
        }
        let submission = Submission::open(dir.path(), "host", "s").unwrap();
        assert_eq!(submission.pending().unwrap().unwrap().request, request);
        let changed = runRequest("/compact changed".into(), None, Some(&empty)).unwrap();
        assert_eq!(
            submission.prepare(changed, None).unwrap_err().code,
            "submission.pending"
        );
        assert_eq!(submission.pending().unwrap().unwrap().key, "key");
    }
}
