use super::Editor::MAX_INPUT;
use crate::Transport::{Failure, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
};
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    #[serde(alias = "text")]
    pub Text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(alias = "transfer")]
    pub Transfer: Option<String>,
    #[serde(alias = "history")]
    pub History: Vec<String>,
    #[serde(default)]
    #[serde(alias = "restoredInputs")]
    pub RestoredInputs: Vec<String>,
    #[serde(default)]
    #[serde(alias = "inputWithdrawals")]
    pub InputWithdrawals: Vec<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    #[serde(alias = "schemaVersion")]
    SchemaVersion: u32,
    #[serde(alias = "scope")]
    Scope: String,
    #[serde(alias = "session")]
    Session: String,
    #[serde(alias = "draft")]
    Draft: Draft,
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
                Ok(pair) if !pair.1.Text.is_empty() => return Ok(pair),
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
        if source.Text.is_empty() {
            return Ok(());
        }
        let receipt = source
            .Transfer
            .get_or_insert_with(|| uuid::Uuid::new_v4().to_string())
            .clone();
        self.save(source)?;
        if destination.Transfer.as_deref() != Some(&receipt) {
            let joined = if destination.Text.is_empty() {
                source.Text.clone()
            } else {
                format!("{}\n{}", destination.Text, source.Text)
            };
            if joined.len() > MAX_INPUT {
                return Err(Failure::new(
                    "terminal.limit",
                    "Combined draft exceeds limit",
                ));
            }
            destination.Text = joined;
            destination.Transfer = Some(receipt);
            target.save(destination)?;
        }
        let mut cleared = source.clone();
        cleared.Text.clear();
        cleared.Transfer = None;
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
                if record.SchemaVersion != 1
                    || record.Scope != scope
                    || record.Session != session
                    || record.Draft.Text.len() > MAX_INPUT
                    || record.Draft.History.len() > 100
                    || record
                        .Draft
                        .History
                        .iter()
                        .any(|entry| entry.len() > MAX_INPUT)
                {
                    return Err(failure("Invalid terminal state"));
                }
                record.Draft
            }
        };
        Ok((store, draft))
    }
    pub fn save(&self, draft: &Draft) -> Result<()> {
        let record = Record {
            SchemaVersion: 1,
            Scope: self.scope.clone(),
            Session: self.session.clone(),
            Draft: draft.clone(),
        };
        crate::Durable::ReplaceFile(&self.path, &serde_json::to_vec(&record).map_err(failure)?)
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

#[cfg(test)]
mod Tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn RecoversDraftTransferFromLegacyRecord() {
        let Directory = tempfile::tempdir().unwrap();
        let (Store, _) = DraftStore::open(Directory.path(), "HostA", "SessionB").unwrap();
        let Path = Store.path.clone();
        drop(Store);
        let Legacy = json!({"schemaVersion":1, "scope":"HostA", "session":"SessionB",
            "draft":{"text":"未发送", "transfer":"Receipt-X", "history":["old"]}});
        fs::write(&Path, Legacy.to_string()).unwrap();
        let (Store, Draft) = DraftStore::open(Directory.path(), "HostA", "SessionB").unwrap();
        assert_eq!(Draft.Transfer.as_deref(), Some("Receipt-X"));
        Store.save(&Draft).unwrap();
        drop(Store);
        let mut Saved: Value = serde_json::from_slice(&fs::read(&Path).unwrap()).unwrap();
        assert_eq!(Saved["Draft"]["Text"], "未发送");
        assert_eq!(Saved["Draft"]["Transfer"], "Receipt-X");
        assert_eq!(Saved["Draft"]["History"], json!(["old"]));
        Saved["session"] = json!("SessionB");
        fs::write(&Path, Saved.to_string()).unwrap();
        assert!(DraftStore::open(Directory.path(), "HostA", "SessionB").is_err());
    }
}
