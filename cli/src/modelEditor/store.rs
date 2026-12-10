//! Host-scoped draft and write-ahead publication, shared by CLI and TUI.
use super::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Draft {
    pub kind: String,
    pub expected: u64,
    pub body: Value,
    pub pending: bool,
    pub published: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Record {
    version: u32,
    scope: String,
    draft: Option<Draft>,
}
pub struct Store {
    path: PathBuf,
    scope: String,
    lock: File,
    pub draft: Option<Draft>,
}
fn storage(_: impl std::fmt::Display) -> Failure {
    fail("storage")
}
impl Store {
    pub fn open(directory: &Path, scope: &str) -> Result<Self> {
        fs::create_dir_all(directory).map_err(storage)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(directory, fs::Permissions::from_mode(0o700)).map_err(storage)?;
        }
        let name = format!("{:x}", Sha256::digest(scope));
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
        lock.try_lock().map_err(|_| fail("busy"))?;
        let path = directory.join(format!("{name}.json"));
        let draft = match File::open(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(storage(error)),
            Ok(file) => {
                let mut bytes = Vec::new();
                file.take(2_097_153)
                    .read_to_end(&mut bytes)
                    .map_err(storage)?;
                if bytes.len() > 2_097_152 {
                    return Err(fail("storage"));
                }
                let record: Record = serde_json::from_slice(&bytes).map_err(storage)?;
                if record.version != 1 || record.scope != scope {
                    return Err(fail("storage"));
                }
                if let Some(stored) = &record.draft {
                    checkIdentity(stored)?;
                    if stored.pending {
                        validate(stored)?;
                    }
                }
                record.draft
            }
        };
        Ok(Self {
            path,
            scope: scope.into(),
            lock,
            draft,
        })
    }
    pub fn save(&mut self, draft: Option<Draft>) -> Result<()> {
        let record = Record {
            version: 1,
            scope: self.scope.clone(),
            draft: draft.clone(),
        };
        let bytes = serde_json::to_vec(&record).map_err(storage)?;
        if bytes.len() > 2_097_152 {
            return Err(fail("storage"));
        }
        crate::durable::replace(&self.path, &bytes).map_err(storage)?;
        self.draft = draft;
        Ok(())
    }
    pub fn current(&self) -> Result<Draft> {
        self.draft.clone().ok_or_else(|| fail("empty"))
    }
    pub fn editable(&self) -> Result<Draft> {
        let draft = self.current()?;
        if draft.pending || draft.published {
            return Err(fail("locked"));
        }
        Ok(draft)
    }
    pub fn replaceable(&self) -> Result<()> {
        if self.draft.as_ref().is_some_and(|draft| !draft.published) {
            return Err(fail("locked"));
        }
        Ok(())
    }
}
impl Drop for Store {
    fn drop(&mut self) {
        // Release explicitly rather than at close, which a forked child can
        // delay. An unlock that fails leaves the lock to the close that follows.
        let _ = self.lock.unlock();
    }
}
