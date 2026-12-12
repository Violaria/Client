//! Updating this client to the one its Host distributes. The program on disk is
//! replaced; a process that runs the former one keeps running it.
use crate::{
    App::State::{Settings, StateHome},
    Durable::SyncDirectory,
    Locale,
    Messages::Message as M,
    Transport::{Failure, Published, Result},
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
const UpdatePlatform: &str = if cfg!(windows) {
    "WindowsX64"
} else if cfg!(target_arch = "aarch64") {
    "LinuxArm64"
} else {
    "LinuxX64"
};
/// Between two automatic checks of a client that stays open.
const CheckPeriod: Duration = Duration::from_secs(6 * 60 * 60);
const ManifestBytes: u64 = 64 << 10;
/// What a download is called in the directory of the program until it is complete.
const StagedPrefix: &str = ".armillary-update-";

/// What a Host distributes, at `/client/manifest.json`.
#[derive(Deserialize)]
struct Manifest {
    Release: String,
    Packages: BTreeMap<String, Package>,
}
impl Manifest {
    /// The package for a platform.
    fn Take(&mut self, Platform: &str) -> Result<Package> {
        let Package = self
            .Packages
            .remove(Platform)
            .ok_or_else(|| Failure::New("Client.UpdateAbsent", Platform))?;
        let Plain = |Name: &str| {
            !Name.starts_with('.')
                && Name
                    .bytes()
                    .all(|Byte| Byte.is_ascii_alphanumeric() || b"._-".contains(&Byte))
        };
        if !Plain(&Package.File) {
            return Err(Invalid("The manifest names no plain file"));
        }
        Ok(Package)
    }
}
#[derive(Deserialize)]
struct Package {
    File: String,
    Size: u64,
    Sha256: String,
    /// The SHA-256 of the program once installed.
    Program: String,
}
/// How this client stands to the one the Host distributes.
pub(super) enum Standing {
    Current,
    Available,
    Installed,
}
/// What a check found: the release and how this client stands to it.
pub(super) struct Found {
    pub Release: String,
    pub Standing: Standing,
}
impl Found {
    pub fn Text(&self, Locale: &Locale) -> String {
        let Release = &self.Release;
        Locale.T(match self.Standing {
            Standing::Current => M::UpdateCurrent { Release },
            Standing::Available => M::UpdateAvailable { Release },
            Standing::Installed => M::UpdateInstalled { Release },
        })
    }
    pub fn Name(&self) -> &'static str {
        match self.Standing {
            Standing::Current => "Current",
            Standing::Available => "Available",
            Standing::Installed => "Installed",
        }
    }
}

static ProgramPath: OnceLock<PathBuf> = OnceLock::new();
/// Remembers where this program is. Once it is replaced, the system no longer tells.
pub(super) fn Remember() {
    if let Ok(Path) = std::env::current_exe() {
        ProgramPath.set(Path).ok();
    }
}
/// Where this program is, or its successor once it is replaced.
pub(super) fn Program() -> Option<&'static Path> {
    ProgramPath.get().map(PathBuf::as_path)
}
fn Failed(Error: impl std::fmt::Display) -> Failure {
    Failure::New("Client.UpdateFailed", Error.to_string())
}
fn Invalid(Detail: &str) -> Failure {
    Failure::New("Client.UpdateInvalid", Detail)
}
/// The installed program this client may replace.
fn Installed() -> Result<&'static Path> {
    let Managed = || Failure::New("Client.UpdateManaged", "This client has another installer");
    if cfg!(feature = "embedded") {
        return Err(Managed());
    }
    let Program = ProgramPath
        .get()
        .ok_or_else(|| Failed("The place of the program is unknown"))?;
    #[cfg(windows)]
    {
        // The installer puts the client here; a copy elsewhere is not its to replace.
        let Home = std::env::var_os("LOCALAPPDATA").ok_or_else(Managed)?;
        let Directory = PathBuf::from(Home).join(r"Programs\Armillary");
        let Same = |Left: &Path, Right: &Path| {
            Some(Left.canonicalize().ok()? == Right.canonicalize().ok()?)
        };
        if Program.parent().and_then(|Parent| Same(Parent, &Directory)) != Some(true) {
            return Err(Managed());
        }
    }
    Ok(Program)
}
async fn Digest(Path: &Path) -> Result<String> {
    let Path = Path.to_owned();
    tokio::task::spawn_blocking(move || {
        let mut Hash = Sha256::new();
        std::io::copy(&mut std::fs::File::open(Path)?, &mut Hash)?;
        Ok::<_, std::io::Error>(format!("{:x}", Hash.finalize()))
    })
    .await
    .map_err(Failed)?
    .map_err(Failed)
}
async fn Manifest(Server: &str) -> Result<Manifest> {
    let mut Response = Published(Server, "/client/manifest.json").await?;
    let mut Bytes = Vec::new();
    while let Some(Chunk) = Response.chunk().await.map_err(Failed)? {
        Bytes.extend_from_slice(&Chunk);
        if Bytes.len() as u64 > ManifestBytes {
            return Err(Invalid("The manifest is too long"));
        }
    }
    serde_json::from_slice(&Bytes).map_err(|Error| Invalid(&Error.to_string()))
}

/// A client the server distributes for one platform.
pub(super) struct Offered(Package);
impl Offered {
    /// The SHA-256 of the program.
    pub fn Program(&self) -> &str {
        &self.0.Program
    }
    pub async fn Fetch(&self, Server: &str, Directory: &Path) -> Result<tempfile::NamedTempFile> {
        Download(Server, &self.0, Directory, "").await
    }
}
pub(super) async fn FetchOffered(Server: &str, Platform: &str) -> Result<Offered> {
    let Package = Manifest(Server).await?.Take(Platform)?;
    if !Package.Program.bytes().all(|Byte| Byte.is_ascii_hexdigit()) {
        return Err(Invalid("The manifest names no digest"));
    }
    Ok(Offered(Package))
}

/// Looks at the client `server` distributes, and installs it when `install` is set and
/// it differs from the installed one.
pub(super) async fn Check(Server: &str, Install: bool) -> Result<Found> {
    let Program = Installed()?;
    let mut Available = Manifest(Server).await?;
    let Package = Available.Take(UpdatePlatform)?;
    let Release = Available.Release;
    let Found = |Standing| Found {
        Release: Release.clone(),
        Standing,
    };
    if Digest(Program).await? == Package.Program {
        return Ok(Found(Standing::Current));
    }
    if !Install {
        return Ok(Found(Standing::Available));
    }
    let Home = StateHome()?;
    std::fs::create_dir_all(&Home).map_err(Failed)?;
    let Lock = std::fs::File::create(Home.join("update.lock")).map_err(Failed)?;
    Lock.try_lock()
        .map_err(|Error| Failure::New("Client.UpdateRunning", Error.to_string()))?;
    // Another client may have installed it meanwhile.
    if Digest(Program).await? == Package.Program {
        return Ok(Found(Standing::Installed));
    }
    let Directory = Program
        .parent()
        .ok_or_else(|| Failed("The program has no directory"))?;
    Clear(Directory);
    Replace(Server, &Package, Program, Directory).await?;
    if Digest(Program).await? != Package.Program {
        return Err(Failed("The installed program differs from the manifest"));
    }
    Ok(Found(Standing::Installed))
}
/// Removes what earlier updates left. A former program that still runs stays.
fn Clear(Directory: &Path) {
    let Ok(Entries) = std::fs::read_dir(Directory) else {
        return;
    };
    for Entry in Entries.flatten() {
        let Name = Entry.file_name();
        let Name = Name.to_string_lossy();
        if Name.starts_with(StagedPrefix) || (cfg!(windows) && Name.ends_with(".old")) {
            std::fs::remove_file(Entry.path()).ok();
        }
    }
}
/// Downloads a package into `directory` and checks it against the manifest.
async fn Download(
    Server: &str,
    Package: &Package,
    Directory: &Path,
    Suffix: &str,
) -> Result<tempfile::NamedTempFile> {
    let mut Staged = tempfile::Builder::new()
        .prefix(StagedPrefix)
        .suffix(Suffix)
        .tempfile_in(Directory)
        .map_err(Failed)?;
    let mut Response = Published(Server, &format!("/client/{}", Package.File)).await?;
    let (mut Hash, mut Size) = (Sha256::new(), 0);
    while let Some(Chunk) = Response
        .chunk()
        .await
        .map_err(|_| Failure::New("Connection.Failed", "The download was interrupted"))?
    {
        Size += Chunk.len() as u64;
        if Size > Package.Size {
            return Err(Invalid("The download is longer than the manifest states"));
        }
        Hash.update(&Chunk);
        Staged.write_all(&Chunk).map_err(Failed)?;
    }
    if Size != Package.Size || format!("{:x}", Hash.finalize()) != Package.Sha256 {
        return Err(Invalid("The download differs from the manifest"));
    }
    Staged.as_file().sync_all().map_err(Failed)?;
    Ok(Staged)
}
#[cfg(not(windows))]
async fn Replace(Server: &str, Package: &Package, Program: &Path, Directory: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let Staged = Download(Server, Package, Directory, "").await?;
    Staged
        .as_file()
        .set_permissions(std::fs::Permissions::from_mode(0o755))
        .map_err(Failed)?;
    Staged.persist(Program).map_err(Failed)?;
    SyncDirectory(Directory).map_err(Failed)
}
#[cfg(windows)]
async fn Replace(Server: &str, Package: &Package, _Program: &Path, Directory: &Path) -> Result<()> {
    let Staged = Download(Server, Package, Directory, ".msi").await?;
    // The installer opens the file for itself.
    let Installer = Staged.into_temp_path();
    for Name in ["armillary.exe", "arml.exe"] {
        let Path = Directory.join(Name);
        if Path.is_file() {
            let Former = Directory.join(format!("{StagedPrefix}{}.old", uuid::Uuid::new_v4()));
            std::fs::rename(&Path, &Former).map_err(Failed)?;
            // No process runs the copy, so the installer can replace it.
            std::fs::copy(&Former, &Path).map_err(Failed)?;
        }
    }
    let Status = tokio::process::Command::new("msiexec")
        .arg("/i")
        .arg(&*Installer)
        // Programs that run the former client are not asked to close.
        .args(["/qn", "/norestart", "MSIRESTARTMANAGERCONTROL=Disable"])
        .status()
        .await
        .map_err(Failed)?;
    // 3010: installed, with a restart asked for.
    if !matches!(Status.code(), Some(0 | 3010)) {
        return Err(Failed(format!("msiexec: {Status}")));
    }
    SyncDirectory(Directory).map_err(Failed)
}

/// The automatic updates of a client that stays open.
pub(crate) struct Watch {
    Found: tokio::sync::mpsc::UnboundedReceiver<std::result::Result<String, Failure>>,
    Task: tokio::task::JoinHandle<()>,
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.Task.abort();
    }
}
impl Watch {
    /// Updates from `server` when it is the Host signed in to, unless the operator turned this off.
    pub(super) fn Start(Server: &str, Settings: &Settings) -> Option<Self> {
        if Settings.AutomaticUpdate == Some(false)
            || Settings.Server.as_deref() != Some(Server)
            || Installed().is_err()
        {
            return None;
        }
        let Server = Server.to_owned();
        let (Sender, Found) = tokio::sync::mpsc::unbounded_channel();
        let Task = tokio::spawn(async move {
            let mut Period = tokio::time::interval(CheckPeriod);
            loop {
                Period.tick().await;
                let Told = match Check(&Server, true).await {
                    Ok(Found {
                        Release,
                        Standing: Standing::Installed,
                    }) => Sender.send(Ok(Release)),
                    Ok(_) => Ok(()),
                    // A Host that distributes no client, one out of reach and an update that
                    // another client is making are not faults of this one.
                    Err(Error)
                        if Error.Disconnected()
                            || ["Client.UpdateAbsent", "Client.UpdateRunning"]
                                .contains(&Error.Code.as_str()) =>
                    {
                        Ok(())
                    }
                    Err(Error) => {
                        super::Client::Record("client update", &Error).ok();
                        Sender.send(Err(Error))
                    }
                };
                if Told.is_err() {
                    return;
                }
            }
        });
        Some(Self { Found, Task })
    }
    /// The release installed since the last call, or the fault that kept it from being installed.
    pub(crate) fn News(&mut self) -> Option<std::result::Result<String, Failure>> {
        self.Found.try_recv().ok()
    }
}
