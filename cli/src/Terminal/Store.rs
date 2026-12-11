use super::Editor::MaxInput;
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
    #[serde(rename = "Text")]
    pub Text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(alias = "transfer")]
    #[serde(rename = "Transfer")]
    pub Transfer: Option<String>,
    #[serde(alias = "history")]
    #[serde(rename = "History")]
    pub History: Vec<String>,
    #[serde(default)]
    #[serde(alias = "restoredInputs")]
    #[serde(rename = "RestoredInputs")]
    pub RestoredInputs: Vec<String>,
    #[serde(default)]
    #[serde(alias = "inputWithdrawals")]
    #[serde(rename = "InputWithdrawals")]
    pub InputWithdrawals: Vec<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    #[serde(alias = "schemaVersion")]
    #[serde(rename = "SchemaVersion")]
    SchemaVersion: u32,
    #[serde(alias = "scope")]
    #[serde(rename = "Scope")]
    Scope: String,
    #[serde(alias = "session")]
    #[serde(rename = "Session")]
    Session: String,
    #[serde(alias = "draft")]
    #[serde(rename = "Draft")]
    Draft: Draft,
}
pub struct DraftStore {
    Path: PathBuf,
    Scope: String,
    Session: String,
    _Lock: File,
}
fn Failure(Error: impl std::fmt::Display) -> Failure {
    Failure::New("Terminal.Storage", Error.to_string())
}
impl DraftStore {
    /// Occupied slots belong to other windows. Reuse the earliest unattended draft.
    pub fn Lobby(Directory: &Path, Scope: &str) -> Result<(Self, Draft)> {
        let mut Empty = None;
        for Index in 0.. {
            let Slot = if Index == 0 {
                "Lobby".to_owned()
            } else {
                format!("lobby-{Index}")
            };
            let Name = Self::Name(Scope, &Slot);
            if Index > 0
                && !Directory.join(format!("{Name}.lock")).exists()
                && let Some(First) = Empty.take()
            {
                return Ok(First);
            }
            match Self::Open(Directory, Scope, &Slot) {
                Ok(Pair) if !Pair.1.Text.is_empty() => return Ok(Pair),
                Ok(Pair) => {
                    Empty.get_or_insert(Pair);
                }
                Err(Error) if Error.Code == "Terminal.DraftBusy" => continue,
                Err(Error) => return Err(Error),
            }
        }
        unreachable!()
    }
    fn Name(Scope: &str, Session: &str) -> String {
        format!("{:x}", Sha256::digest(format!("{Scope}\0{Session}")))
    }
    /// Save the destination before clearing the source. The receipt makes a retry after a crash idempotent.
    pub fn Transfer(
        &self,
        Source: &mut Draft,
        Target: &Self,
        Destination: &mut Draft,
    ) -> Result<()> {
        if Source.Text.is_empty() {
            return Ok(());
        }
        let Receipt = Source
            .Transfer
            .get_or_insert_with(|| uuid::Uuid::new_v4().to_string())
            .clone();
        self.Save(Source)?;
        if Destination.Transfer.as_deref() != Some(&Receipt) {
            let Joined = if Destination.Text.is_empty() {
                Source.Text.clone()
            } else {
                format!("{}\n{}", Destination.Text, Source.Text)
            };
            if Joined.len() > MaxInput {
                return Err(Failure::New(
                    "Terminal.Limit",
                    "Combined draft exceeds limit",
                ));
            }
            Destination.Text = Joined;
            Destination.Transfer = Some(Receipt);
            Target.Save(Destination)?;
        }
        let mut Cleared = Source.clone();
        Cleared.Text.clear();
        Cleared.Transfer = None;
        self.Save(&Cleared)?;
        *Source = Cleared;
        Ok(())
    }
    pub fn Open(Directory: &Path, Scope: &str, Session: &str) -> Result<(Self, Draft)> {
        fs::create_dir_all(Directory).map_err(Failure)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(Directory, fs::Permissions::from_mode(0o700)).map_err(Failure)?;
        }
        let Name = Self::Name(Scope, Session);
        let mut Options = OpenOptions::new();
        Options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            Options.mode(0o600);
        }
        let Lock = Options
            .open(Directory.join(format!("{Name}.lock")))
            .map_err(Failure)?;
        Lock.try_lock().map_err(|Error| match Error {
            std::fs::TryLockError::WouldBlock => {
                Failure::New("Terminal.DraftBusy", "Draft already open")
            }
            std::fs::TryLockError::Error(Source) => Failure(Source),
        })?;
        let Store = Self {
            Path: Directory.join(format!("{Name}.json")),
            Scope: Scope.into(),
            Session: Session.into(),
            _Lock: Lock,
        };
        let Draft = match fs::read(&Store.Path) {
            Err(Error) if Error.kind() == std::io::ErrorKind::NotFound => Draft::default(),
            Err(Error) => return Err(Failure(Error)),
            Ok(Bytes) => {
                let Record: Record = serde_json::from_slice(&Bytes).map_err(Failure)?;
                if Record.SchemaVersion != 1
                    || Record.Scope != Scope
                    || Record.Session != Session
                    || Record.Draft.Text.len() > MaxInput
                    || Record.Draft.History.len() > 100
                    || Record
                        .Draft
                        .History
                        .iter()
                        .any(|Entry| Entry.len() > MaxInput)
                {
                    return Err(Failure("Invalid terminal state"));
                }
                Record.Draft
            }
        };
        Ok((Store, Draft))
    }
    pub fn Save(&self, Draft: &Draft) -> Result<()> {
        let Record = Record {
            SchemaVersion: 1,
            Scope: self.Scope.clone(),
            Session: self.Session.clone(),
            Draft: Draft.clone(),
        };
        crate::Durable::ReplaceFile(&self.Path, &serde_json::to_vec(&Record).map_err(Failure)?)
            .map_err(Failure)
    }
}

impl Drop for DraftStore {
    fn drop(&mut self) {
        // Release explicitly: a concurrently forked child may briefly retain
        // the open file description until exec, even with CLOEXEC enabled. An
        // unlock that fails leaves the lock to the close that follows.
        let _ = self._Lock.unlock();
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn RecoversDraftTransferFromLegacyRecord() {
        let Directory = tempfile::tempdir().unwrap();
        let (Store, _) = DraftStore::Open(Directory.path(), "HostA", "SessionB").unwrap();
        let Path = Store.Path.clone();
        drop(Store);
        let Legacy = json!({"SchemaVersion":1, "Scope":"HostA", "Session":"SessionB",
            "Draft":{"Text":"未发送", "transfer":"Receipt-X", "History":["old"]}});
        fs::write(&Path, Legacy.to_string()).unwrap();
        let (Store, Draft) = DraftStore::Open(Directory.path(), "HostA", "SessionB").unwrap();
        assert_eq!(Draft.Transfer.as_deref(), Some("Receipt-X"));
        Store.Save(&Draft).unwrap();
        drop(Store);
        let mut Saved: Value = serde_json::from_slice(&fs::read(&Path).unwrap()).unwrap();
        assert_eq!(Saved["Draft"]["Text"], "未发送");
        assert_eq!(Saved["Draft"]["Transfer"], "Receipt-X");
        assert_eq!(Saved["Draft"]["History"], json!(["old"]));
        Saved["Session"] = json!("SessionB");
        fs::write(&Path, Saved.to_string()).unwrap();
        assert!(DraftStore::Open(Directory.path(), "HostA", "SessionB").is_err());
    }
}
