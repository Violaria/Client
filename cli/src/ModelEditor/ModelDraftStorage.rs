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
#[serde(deny_unknown_fields)]
pub struct Draft {
    #[serde(alias = "kind")]
    #[serde(rename = "Kind")]
    pub Kind: String,
    #[serde(alias = "expected")]
    #[serde(rename = "Expected")]
    pub Expected: u64,
    #[serde(alias = "body")]
    #[serde(rename = "Body")]
    pub Body: Value,
    #[serde(alias = "pending")]
    #[serde(rename = "Pending")]
    pub Pending: bool,
    #[serde(alias = "published")]
    #[serde(rename = "Published")]
    pub Published: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    #[serde(alias = "version")]
    #[serde(rename = "Version")]
    Version: u32,
    #[serde(alias = "scope")]
    #[serde(rename = "Scope")]
    Scope: String,
    #[serde(alias = "draft")]
    #[serde(rename = "Draft")]
    Draft: Option<Draft>,
}
pub struct Store {
    Path: PathBuf,
    Scope: String,
    Lock: File,
    pub Draft: Option<Draft>,
}
fn Storage(_: impl std::fmt::Display) -> Failure {
    Fail("Storage")
}
impl Store {
    pub fn Open(Directory: &Path, Scope: &str) -> Result<Self> {
        fs::create_dir_all(Directory).map_err(Storage)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(Directory, fs::Permissions::from_mode(0o700)).map_err(Storage)?;
        }
        let Name = format!("{:x}", Sha256::digest(Scope));
        let mut Options = OpenOptions::new();
        Options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            Options.mode(0o600);
        }
        let Lock = Options
            .open(Directory.join(format!("{Name}.lock")))
            .map_err(Storage)?;
        Lock.try_lock().map_err(|_| Fail("Busy"))?;
        let Path = Directory.join(format!("{Name}.json"));
        let Draft = match File::open(&Path) {
            Err(Error) if Error.kind() == std::io::ErrorKind::NotFound => None,
            Err(Error) => return Err(Storage(Error)),
            Ok(File) => {
                let mut Bytes = Vec::new();
                File.take(2_097_153)
                    .read_to_end(&mut Bytes)
                    .map_err(Storage)?;
                if Bytes.len() > 2_097_152 {
                    return Err(Fail("Storage"));
                }
                let Record: Record = serde_json::from_slice(&Bytes).map_err(Storage)?;
                if Record.Version != 1 || Record.Scope != Scope {
                    return Err(Fail("Storage"));
                }
                if let Some(Stored) = &Record.Draft {
                    CheckIdentity(Stored)?;
                    if Stored.Pending {
                        Validate(Stored)?;
                    }
                }
                Record.Draft
            }
        };
        Ok(Self {
            Path,
            Scope: Scope.into(),
            Lock,
            Draft,
        })
    }
    pub fn Save(&mut self, Draft: Option<Draft>) -> Result<()> {
        let Record = Record {
            Version: 1,
            Scope: self.Scope.clone(),
            Draft: Draft.clone(),
        };
        let Bytes = serde_json::to_vec(&Record).map_err(Storage)?;
        if Bytes.len() > 2_097_152 {
            return Err(Fail("Storage"));
        }
        crate::Durable::ReplaceFile(&self.Path, &Bytes).map_err(Storage)?;
        self.Draft = Draft;
        Ok(())
    }
    pub fn Current(&self) -> Result<Draft> {
        self.Draft.clone().ok_or_else(|| Fail("Empty"))
    }
    pub fn Editable(&self) -> Result<Draft> {
        let Draft = self.Current()?;
        if Draft.Pending || Draft.Published {
            return Err(Fail("Locked"));
        }
        Ok(Draft)
    }
    pub fn Replaceable(&self) -> Result<()> {
        if self.Draft.as_ref().is_some_and(|Draft| !Draft.Published) {
            return Err(Fail("Locked"));
        }
        Ok(())
    }
}
impl Drop for Store {
    fn drop(&mut self) {
        // Release explicitly rather than at close, which a forked child can
        // delay. An unlock that fails leaves the lock to the close that follows.
        let _ = self.Lock.unlock();
    }
}
