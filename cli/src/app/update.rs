//! Updating this client to the one its Host distributes. The program on disk is
//! replaced; a process that runs the former one keeps running it.
use crate::{
    Locale,
    app::state::{Settings, stateHome},
    durable::syncDirectory,
    messages::Message as M,
    transport::{Failure, Result, published},
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::Write,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::Duration,
};

/// The package of this client's platform in a manifest.
const PLATFORM: &str = if cfg!(windows) {
    "windowsX64"
} else {
    "linuxX64"
};
/// Between two automatic checks of a client that stays open.
const PERIOD: Duration = Duration::from_secs(6 * 60 * 60);
const MANIFEST_BYTES: u64 = 64 << 10;
/// What a download is called in the directory of the program until it is complete.
const STAGED: &str = ".armillary-update-";

/// What a Host distributes, at `/client/manifest.json`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    release: String,
    packages: BTreeMap<String, Package>,
}
impl Manifest {
    /// The package for a platform.
    fn take(&mut self, platform: &str) -> Result<Package> {
        let package = self
            .packages
            .remove(platform)
            .ok_or_else(|| Failure::new("client.updateAbsent", platform))?;
        let plain = |name: &str| {
            !name.starts_with('.')
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        };
        if !plain(&package.file) {
            return Err(invalid("The manifest names no plain file"));
        }
        Ok(package)
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Package {
    file: String,
    size: u64,
    sha256: String,
    /// The SHA-256 of the program once installed.
    program: String,
}
/// How this client stands to the one the Host distributes.
pub(super) enum Standing {
    Current,
    Available,
    Installed,
}
/// What a check found: the release and how this client stands to it.
pub(super) struct Found {
    pub release: String,
    pub standing: Standing,
}
impl Found {
    pub fn text(&self, locale: &Locale) -> String {
        let release = &self.release;
        locale.t(match self.standing {
            Standing::Current => M::UpdateCurrent { release },
            Standing::Available => M::UpdateAvailable { release },
            Standing::Installed => M::UpdateInstalled { release },
        })
    }
    pub fn name(&self) -> &'static str {
        match self.standing {
            Standing::Current => "current",
            Standing::Available => "available",
            Standing::Installed => "installed",
        }
    }
}

static PROGRAM: OnceLock<PathBuf> = OnceLock::new();
/// Remembers where this program is. Once it is replaced, the system no longer tells.
pub(super) fn remember() {
    if let Ok(path) = std::env::current_exe() {
        PROGRAM.set(path).ok();
    }
}
fn failed(error: impl std::fmt::Display) -> Failure {
    Failure::new("client.updateFailed", error.to_string())
}
fn invalid(detail: &str) -> Failure {
    Failure::new("client.updateInvalid", detail)
}
/// The installed program this client may replace.
fn installed() -> Result<&'static Path> {
    let managed = || Failure::new("client.updateManaged", "This client has another installer");
    if cfg!(feature = "embedded") {
        return Err(managed());
    }
    let program = PROGRAM
        .get()
        .ok_or_else(|| failed("The place of the program is unknown"))?;
    #[cfg(windows)]
    {
        // The installer puts the client here; a copy elsewhere is not its to replace.
        let home = std::env::var_os("LOCALAPPDATA").ok_or_else(managed)?;
        let directory = PathBuf::from(home).join(r"Programs\Armillary");
        let same = |left: &Path, right: &Path| {
            Some(left.canonicalize().ok()? == right.canonicalize().ok()?)
        };
        if program.parent().and_then(|parent| same(parent, &directory)) != Some(true) {
            return Err(managed());
        }
    }
    Ok(program)
}
async fn digest(path: &Path) -> Result<String> {
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || {
        let mut hash = Sha256::new();
        std::io::copy(&mut std::fs::File::open(path)?, &mut hash)?;
        Ok::<_, std::io::Error>(format!("{:x}", hash.finalize()))
    })
    .await
    .map_err(failed)?
    .map_err(failed)
}
async fn manifest(server: &str) -> Result<Manifest> {
    let mut response = published(server, "/client/manifest.json").await?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(failed)? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() as u64 > MANIFEST_BYTES {
            return Err(invalid("The manifest is too long"));
        }
    }
    serde_json::from_slice(&bytes).map_err(|error| invalid(&error.to_string()))
}

/// A client the server distributes for one platform.
pub(super) struct Offered(Package);
impl Offered {
    /// The SHA-256 of the program.
    pub fn program(&self) -> &str {
        &self.0.program
    }
    pub async fn fetch(&self, server: &str, directory: &Path) -> Result<tempfile::NamedTempFile> {
        download(server, &self.0, directory, "").await
    }
}
pub(super) async fn offered(server: &str, platform: &str) -> Result<Offered> {
    let package = manifest(server).await?.take(platform)?;
    if !package.program.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(invalid("The manifest names no digest"));
    }
    Ok(Offered(package))
}

/// Looks at the client `server` distributes, and installs it when `install` is set and
/// it differs from the installed one.
pub(super) async fn check(server: &str, install: bool) -> Result<Found> {
    let program = installed()?;
    let mut offered = manifest(server).await?;
    let package = offered.take(PLATFORM)?;
    let release = offered.release;
    let found = |standing| Found {
        release: release.clone(),
        standing,
    };
    if digest(program).await? == package.program {
        return Ok(found(Standing::Current));
    }
    if !install {
        return Ok(found(Standing::Available));
    }
    let home = stateHome()?;
    std::fs::create_dir_all(&home).map_err(failed)?;
    let lock = std::fs::File::create(home.join("update.lock")).map_err(failed)?;
    lock.try_lock()
        .map_err(|error| Failure::new("client.updateRunning", error.to_string()))?;
    // Another client may have installed it meanwhile.
    if digest(program).await? == package.program {
        return Ok(found(Standing::Installed));
    }
    let directory = program
        .parent()
        .ok_or_else(|| failed("The program has no directory"))?;
    clear(directory);
    replace(server, &package, program, directory).await?;
    if digest(program).await? != package.program {
        return Err(failed("The installed program differs from the manifest"));
    }
    Ok(found(Standing::Installed))
}
/// Removes what earlier updates left. A former program that still runs stays.
fn clear(directory: &Path) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(STAGED) || (cfg!(windows) && name.ends_with(".old")) {
            std::fs::remove_file(entry.path()).ok();
        }
    }
}
/// Downloads a package into `directory` and checks it against the manifest.
async fn download(
    server: &str,
    package: &Package,
    directory: &Path,
    suffix: &str,
) -> Result<tempfile::NamedTempFile> {
    let mut staged = tempfile::Builder::new()
        .prefix(STAGED)
        .suffix(suffix)
        .tempfile_in(directory)
        .map_err(failed)?;
    let mut response = published(server, &format!("/client/{}", package.file)).await?;
    let (mut hash, mut size) = (Sha256::new(), 0);
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| Failure::new("connection.failed", "The download was interrupted"))?
    {
        size += chunk.len() as u64;
        if size > package.size {
            return Err(invalid("The download is longer than the manifest states"));
        }
        hash.update(&chunk);
        staged.write_all(&chunk).map_err(failed)?;
    }
    if size != package.size || format!("{:x}", hash.finalize()) != package.sha256 {
        return Err(invalid("The download differs from the manifest"));
    }
    staged.as_file().sync_all().map_err(failed)?;
    Ok(staged)
}
#[cfg(not(windows))]
async fn replace(server: &str, package: &Package, program: &Path, directory: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let staged = download(server, package, directory, "").await?;
    staged
        .as_file()
        .set_permissions(std::fs::Permissions::from_mode(0o755))
        .map_err(failed)?;
    staged.persist(program).map_err(failed)?;
    syncDirectory(directory).map_err(failed)
}
#[cfg(windows)]
async fn replace(server: &str, package: &Package, _program: &Path, directory: &Path) -> Result<()> {
    let staged = download(server, package, directory, ".msi").await?;
    // The installer opens the file for itself.
    let installer = staged.into_temp_path();
    for name in ["armillary.exe", "arml.exe"] {
        let path = directory.join(name);
        if path.is_file() {
            let former = directory.join(format!("{STAGED}{}.old", uuid::Uuid::new_v4()));
            std::fs::rename(&path, &former).map_err(failed)?;
            // No process runs the copy, so the installer can replace it.
            std::fs::copy(&former, &path).map_err(failed)?;
        }
    }
    let status = tokio::process::Command::new("msiexec")
        .arg("/i")
        .arg(&*installer)
        // Programs that run the former client are not asked to close.
        .args(["/qn", "/norestart", "MSIRESTARTMANAGERCONTROL=Disable"])
        .status()
        .await
        .map_err(failed)?;
    // 3010: installed, with a restart asked for.
    if !matches!(status.code(), Some(0 | 3010)) {
        return Err(failed(format!("msiexec: {status}")));
    }
    syncDirectory(directory).map_err(failed)
}

/// The automatic updates of a client that stays open.
pub(crate) struct Watch {
    found: tokio::sync::mpsc::UnboundedReceiver<std::result::Result<String, Failure>>,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl Watch {
    /// Updates from `server` when it is the Host signed in to, unless the operator turned this off.
    pub(super) fn start(server: &str, settings: &Settings) -> Option<Self> {
        if settings.automaticUpdate == Some(false)
            || settings.server.as_deref() != Some(server)
            || installed().is_err()
        {
            return None;
        }
        let server = server.to_owned();
        let (sender, found) = tokio::sync::mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            let mut period = tokio::time::interval(PERIOD);
            loop {
                period.tick().await;
                let told = match check(&server, true).await {
                    Ok(Found {
                        release,
                        standing: Standing::Installed,
                    }) => sender.send(Ok(release)),
                    Ok(_) => Ok(()),
                    // A Host that distributes no client, one out of reach and an update that
                    // another client is making are not faults of this one.
                    Err(error)
                        if error.disconnected()
                            || ["client.updateAbsent", "client.updateRunning"]
                                .contains(&error.code.as_str()) =>
                    {
                        Ok(())
                    }
                    Err(error) => {
                        super::client::record("client update", &error).ok();
                        sender.send(Err(error))
                    }
                };
                if told.is_err() {
                    return;
                }
            }
        });
        Some(Self { found, task })
    }
    /// The release installed since the last call, or the fault that kept it from being installed.
    pub(crate) fn news(&mut self) -> Option<std::result::Result<String, Failure>> {
        self.found.try_recv().ok()
    }
}
