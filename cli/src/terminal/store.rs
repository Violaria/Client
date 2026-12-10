use super::editor::MAX_INPUT;
use crate::transport::{Failure, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
};
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Draft {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transfer: Option<String>,
    pub history: Vec<String>,
    #[serde(default)]
    pub restoredInputs: Vec<String>,
    #[serde(default)]
    pub inputWithdrawals: Vec<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Record {
    schemaVersion: u32,
    scope: String,
    session: String,
    draft: Draft,
}
pub struct DraftStore {
    path: PathBuf,
    scope: String,
    session: String,
    _lock: File,
}
fn failure(error: impl std::fmt::Display) -> Failure {
    Failure::new("terminal.storage", error.to_string())
}
impl DraftStore {
    /// Occupied slots belong to other windows. Reuse the earliest unattended draft.
    pub fn lobby(directory: &Path, scope: &str) -> Result<(Self, Draft)> {
        let mut empty = None;
        for index in 0.. {
            let slot = if index == 0 {
                "lobby".to_owned()
            } else {
                format!("lobby-{index}")
            };
            let name = Self::name(scope, &slot);
            if index > 0
                && !directory.join(format!("{name}.lock")).exists()
                && let Some(first) = empty.take()
            {
                return Ok(first);
            }
            match Self::open(directory, scope, &slot) {
                Ok(pair) if !pair.1.text.is_empty() => return Ok(pair),
                Ok(pair) => {
                    empty.get_or_insert(pair);
                }
                Err(error) if error.code == "terminal.draftBusy" => continue,
                Err(error) => return Err(error),
            }
        }
        unreachable!()
    }
    fn name(scope: &str, session: &str) -> String {
        format!("{:x}", Sha256::digest(format!("{scope}\0{session}")))
    }
    /// Save the destination before clearing the source. The receipt makes a retry after a crash idempotent.
    pub fn transfer(
        &self,
        source: &mut Draft,
        target: &Self,
        destination: &mut Draft,
    ) -> Result<()> {
        if source.text.is_empty() {
            return Ok(());
        }
        let receipt = source
            .transfer
            .get_or_insert_with(|| uuid::Uuid::new_v4().to_string())
            .clone();
        self.save(source)?;
        if destination.transfer.as_deref() != Some(&receipt) {
            let joined = if destination.text.is_empty() {
                source.text.clone()
            } else {
                format!("{}\n{}", destination.text, source.text)
            };
            if joined.len() > MAX_INPUT {
                return Err(Failure::new(
                    "terminal.limit",
                    "Combined draft exceeds limit",
                ));
            }
            destination.text = joined;
            destination.transfer = Some(receipt);
            target.save(destination)?;
        }
        let mut cleared = source.clone();
        cleared.text.clear();
        cleared.transfer = None;
        self.save(&cleared)?;
        *source = cleared;
        Ok(())
    }
    pub fn open(directory: &Path, scope: &str, session: &str) -> Result<(Self, Draft)> {
        fs::create_dir_all(directory).map_err(failure)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(directory, fs::Permissions::from_mode(0o700)).map_err(failure)?;
        }
        let name = Self::name(scope, session);
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let lock = options
            .open(directory.join(format!("{name}.lock")))
            .map_err(failure)?;
        lock.try_lock().map_err(|error| match error {
            std::fs::TryLockError::WouldBlock => {
                Failure::new("terminal.draftBusy", "Draft already open")
            }
            std::fs::TryLockError::Error(source) => failure(source),
        })?;
        let store = Self {
            path: directory.join(format!("{name}.json")),
            scope: scope.into(),
            session: session.into(),
            _lock: lock,
        };
        let draft = match fs::read(&store.path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Draft::default(),
            Err(error) => return Err(failure(error)),
            Ok(bytes) => {
                let record: Record = serde_json::from_slice(&bytes).map_err(failure)?;
                if record.schemaVersion != 1
                    || record.scope != scope
                    || record.session != session
                    || record.draft.text.len() > MAX_INPUT
                    || record.draft.history.len() > 100
                    || record
                        .draft
                        .history
                        .iter()
                        .any(|entry| entry.len() > MAX_INPUT)
                {
                    return Err(failure("Invalid terminal state"));
                }
                record.draft
            }
        };
        Ok((store, draft))
    }
    pub fn save(&self, draft: &Draft) -> Result<()> {
        let record = Record {
            schemaVersion: 1,
            scope: self.scope.clone(),
            session: self.session.clone(),
            draft: draft.clone(),
        };
        crate::durable::replace(&self.path, &serde_json::to_vec(&record).map_err(failure)?)
            .map_err(failure)
    }
}

impl Drop for DraftStore {
    fn drop(&mut self) {
        // Release explicitly: a concurrently forked child may briefly retain
        // the open file description until exec, even with CLOEXEC enabled. An
        // unlock that fails leaves the lock to the close that follows.
        let _ = self._lock.unlock();
    }
}
