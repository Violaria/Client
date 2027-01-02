//! This device as the place Sessions work in: the folders its operator
//! allowed, and the connection that runs the calls of a Host in them.
pub mod Enrollment;
pub mod Pairing;
use crate::Phones;
use crate::Project::FolderWorkspace::{self, Folder, Ledger, Remote};
use crate::{
    Profile::{ConfigHome, StateHome, StoreKey},
    Registry::{Operation, PathValue::Identifier},
    Transport::{Client, Failure, FrameDecoder, ReadKey, Result},
};
use ArmillaryProtocol::{
    DeviceCall, DeviceCallKind, DeviceCapabilities, DeviceJoin, DeviceJoined, DeviceLease,
    DeviceList, DeviceProgram, DeviceReply, DeviceView, FolderMode, ValidateDocument,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::Digest;
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{Notify, watch},
    task::JoinHandle,
};

/// Between two signs of life.
const BeatInterval: Duration = Duration::from_secs(30);
/// Between two attempts to connect, or to look whether another process is connected.
const Retry: Duration = Duration::from_secs(3);
/// How long the background process is waited for before this process connects the device itself.
const BackgroundStart: Duration = Duration::from_secs(5);
/// Between two looks for the connection of the background process while it starts.
const BackgroundPoll: Duration = Duration::from_millis(300);
/// How long an answer is offered to a Host that cannot be reached.
const Answer: Duration = Duration::from_secs(300);
/// Between two attempts of a device whose membership the operator has to renew.
const Readmission: Duration = Duration::from_secs(60);
/// What ends the membership of this device until its operator joins it again.
pub const MembershipFaults: [&str; 3] =
    ["Device.Revoked", "Device.LeaseExpired", "Device.Duplicate"];

fn Fault(Error: impl std::fmt::Display) -> Failure {
    Failure::New("File.State", Error.to_string())
}

/// What this device keeps about itself.
#[derive(Serialize, Deserialize)]
struct DeviceProfile {
    /// The ID this device gave itself before Hosts assigned them; a Host
    /// that knew it under this ID keeps its folders when it joins.
    #[serde(alias = "id")]
    #[serde(rename = "Id")]
    Id: String,
    /// The ID each Host assigned this device, by the Host's address.
    #[serde(default, rename = "Hosts")]
    Hosts: BTreeMap<String, String>,
    /// The folders mounted for Sessions, with the mode of each; a plain path
    /// of an earlier profile is a read-write mount.
    #[serde(default, alias = "folders")]
    #[serde(rename = "Folders")]
    Folders: Vec<Mount>,
    /// The folders unmounted on the Host that keeps them with their
    /// Sessions; mounted here again when the Host mounts them again.
    #[serde(default, rename = "Unmounted", skip_serializing_if = "Vec::is_empty")]
    Unmounted: Vec<Mount>,
    /// The programs remote commands may run, once the operator allows them
    /// on the Host.
    #[serde(default, rename = "Programs")]
    Programs: Vec<DeviceProgram>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    Phones: Vec<Phones::Binding>,
    /// The port on which this device accepts direct transfers; any port
    /// when absent.
    #[serde(default, rename = "TransferPort")]
    TransferPort: Option<u16>,
    /// Addresses with ports at which other devices reach this one besides
    /// its interfaces, such as a port its router forwards or FRP maps.
    #[serde(default, rename = "Addresses")]
    Addresses: Vec<String>,
    /// Whether Sessions and the operator may open shells on this device.
    #[serde(default, rename = "ShellAccess")]
    ShellAccess: bool,
}
/// Whether a tool changes the files of its folder or runs a command there.
fn Changes(Name: &str) -> bool {
    matches!(
        Name,
        "Write" | "Edit" | "NotebookEdit" | "ApplyPatch" | "Exec"
    )
}
/// A folder mounted for Sessions and how they may use it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "MountRecord")]
pub struct Mount {
    #[serde(rename = "Path")]
    pub Path: String,
    #[serde(rename = "Mode")]
    pub Mode: FolderMode,
}
/// A mount as profiles keep it: a path alone, as before mounts had modes, or
/// a path with its mode.
#[derive(Deserialize)]
#[serde(untagged)]
enum MountRecord {
    Path(String),
    Mount {
        #[serde(rename = "Path")]
        Path: String,
        #[serde(default = "ReadWrite", rename = "Mode")]
        Mode: FolderMode,
    },
}
fn ReadWrite() -> FolderMode {
    FolderMode::ReadWrite
}
impl From<MountRecord> for Mount {
    fn from(Record: MountRecord) -> Self {
        match Record {
            MountRecord::Path(Path) => Mount {
                Path,
                Mode: FolderMode::ReadWrite,
            },
            MountRecord::Mount { Path, Mode } => Mount { Path, Mode },
        }
    }
}
pub(crate) fn CheckLocalAccess(State: &Path) -> Result<()> {
    for File in ["device.json", "computer.json"] {
        let Data = match std::fs::read(State.join(File)) {
            Ok(Data) => Data,
            Err(E) if E.kind() == std::io::ErrorKind::NotFound => continue,
            Err(E) => return Err(Fault(E)),
        };
        let P: DeviceProfile = serde_json::from_slice(&Data).map_err(Fault)?;
        if P.ShellAccess || !P.Programs.is_empty() || !P.Folders.is_empty() {
            return Err(Failure::New("Phone.Denied", "Generic access is enabled"));
        }
    }
    Ok(())
}
/// Serialize first registration and allowlist updates across CLI and desktop processes.
fn WithProfile<T>(
    State: &Path,
    Operation: impl FnOnce(&mut DeviceProfile) -> (T, bool),
) -> Result<T> {
    std::fs::create_dir_all(State).map_err(Fault)?;
    let Guard = std::fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(State.join("DeviceProfile.lock"))
        .map_err(Fault)?;
    Guard.lock().map_err(Fault)?;
    let Path = State.join("device.json");
    // Before devices were called so, the profile was `computer.json`.
    let Earlier = State.join("computer.json");
    if !Path.exists() && Earlier.exists() {
        std::fs::rename(&Earlier, &Path).map_err(Fault)?;
    }
    let (mut Record, Created) = match std::fs::read(&Path) {
        Ok(Bytes) => (serde_json::from_slice(&Bytes).map_err(Fault)?, false),
        Err(Error) if Error.kind() == std::io::ErrorKind::NotFound => (
            DeviceProfile {
                Id: uuid::Uuid::new_v4().to_string(),
                Hosts: BTreeMap::new(),
                Folders: Vec::new(),
                Unmounted: Vec::new(),
                Programs: Vec::new(),
                Phones: Vec::new(),
                TransferPort: None,
                Addresses: Vec::new(),
                ShellAccess: false,
            },
            true,
        ),
        Err(Error) => return Err(Fault(Error)),
    };
    let (Result, Changed) = Operation(&mut Record);
    if Created || Changed {
        Phones::CheckIsolation(
            State,
            &Record.Phones,
            Record.ShellAccess || !Record.Programs.is_empty() || !Record.Folders.is_empty(),
        )?;
        crate::Durable::ReplaceFile(&Path, &serde_json::to_vec_pretty(&Record).map_err(Fault)?)
            .map_err(Fault)?;
    }
    Ok(Result)
}
/// The ID the Host of `client` assigned this device, once it joined.
pub fn Identity(Client: &Client) -> Result<Option<String>> {
    WithProfile(&StateHome()?, |Record| {
        (Record.Hosts.get(Client.Server()).cloned(), false)
    })
}
pub fn IsAllowed(Path: &str) -> Result<bool> {
    AllowedInProfile(&StateHome()?, Path)
}
fn AllowedInProfile(State: &Path, Path: &str) -> Result<bool> {
    Ok(MountIn(State, Path)?.is_some())
}
/// The mount at exactly `path`, when the folder is mounted.
fn MountIn(State: &Path, Path: &str) -> Result<Option<Mount>> {
    WithProfile(State, |Record| {
        (
            Record
                .Folders
                .iter()
                .find(|Folder| Folder.Path == Path)
                .cloned(),
            false,
        )
    })
}
/// Allows Sessions in a folder, read-write unless it is mounted already.
pub fn Allow(Path: &str) -> Result<()> {
    WithProfile(&StateHome()?, |Record| {
        let Changed = !Record.Folders.iter().any(|Folder| Folder.Path == Path);
        if Changed {
            Record.Folders.push(Mount {
                Path: Path.into(),
                Mode: FolderMode::ReadWrite,
            });
        }
        ((), Changed)
    })
}
/// Mounts a folder in `mode`, or changes the mode it is mounted in.
pub fn MountFolder(Path: &str, Mode: FolderMode) -> Result<()> {
    WithProfile(&StateHome()?, |Record| {
        Record.Unmounted.retain(|Folder| Folder.Path != Path);
        match Record.Folders.iter_mut().find(|Folder| Folder.Path == Path) {
            Some(Folder) if Folder.Mode == Mode => ((), false),
            Some(Folder) => {
                Folder.Mode = Mode;
                ((), true)
            }
            None => {
                Record.Folders.push(Mount {
                    Path: Path.into(),
                    Mode,
                });
                ((), true)
            }
        }
    })
}
/// Withdraws the allowance of a folder; whether it was mounted.
pub fn UnmountFolder(Path: &str) -> Result<bool> {
    WithProfile(&StateHome()?, |Record| {
        let Before = Record.Folders.len();
        Record.Folders.retain(|Folder| Folder.Path != Path);
        let Removed = Record.Folders.len() != Before;
        (Removed, Removed)
    })
}
/// Unmounts a folder here and remembers it, so that the Host may mount it
/// again; whether it was mounted.
fn SetAside(Path: &str) -> Result<bool> {
    WithProfile(&StateHome()?, |Record| {
        let Some(At) = Record.Folders.iter().position(|Folder| Folder.Path == Path) else {
            return (false, false);
        };
        let Folder = Record.Folders.remove(At);
        Record.Unmounted.retain(|Kept| Kept.Path != Path);
        Record.Unmounted.push(Folder);
        (true, true)
    })
}
/// The folders this device mounts.
pub fn Mounts() -> Result<Vec<Mount>> {
    WithProfile(&StateHome()?, |Record| (Record.Folders.clone(), false))
}
/// The folders unmounted on the Host, which keeps them with their Sessions.
pub fn Unmounted() -> Result<Vec<Mount>> {
    WithProfile(&StateHome()?, |Record| (Record.Unmounted.clone(), false))
}
/// Follows the Host: a mount it unmounted is set aside, one it mounted again
/// returns, and one it forgot is withdrawn; the paths withdrawn or set aside.
fn Withdraw(State: &Path, Mounted: &[String], Unmounted: &[String]) -> Result<Vec<String>> {
    WithProfile(State, |Record| {
        let Before = (Record.Folders.clone(), Record.Unmounted.clone());
        let (Kept, Away): (Vec<Mount>, Vec<Mount>) = std::mem::take(&mut Record.Folders)
            .into_iter()
            .partition(|Folder| Mounted.contains(&Folder.Path));
        let Gone: Vec<String> = Away.iter().map(|Folder| Folder.Path.clone()).collect();
        let (Back, Aside): (Vec<Mount>, Vec<Mount>) = std::mem::take(&mut Record.Unmounted)
            .into_iter()
            .chain(Away)
            .filter(|Folder| Mounted.contains(&Folder.Path) || Unmounted.contains(&Folder.Path))
            .partition(|Folder| Mounted.contains(&Folder.Path));
        Record.Folders = Kept.into_iter().chain(Back).collect();
        Record.Unmounted = Aside;
        let Changed = (&Record.Folders, &Record.Unmounted) != (&Before.0, &Before.1);
        (Gone, Changed)
    })
}
/// The programs registered for remote commands.
pub fn Programs() -> Result<Vec<DeviceProgram>> {
    ProgramsIn(&StateHome()?)
}
fn ProgramsIn(State: &Path) -> Result<Vec<DeviceProgram>> {
    WithProfile(State, |Record| (Record.Programs.clone(), false))
}
/// Registers the program at `path` under `name` with the SHA-256 of its
/// file; a program of the same name is replaced. The Host lists it, and
/// Sessions run it once the operator allows it there.
pub fn Register(Name: &str, Path: &str) -> Result<DeviceProgram> {
    let Located = std::fs::canonicalize(Path)
        .map_err(|Error| Failure::New("Execution.NotFound", format!("{Path}: {Error}")))?;
    if !Located.is_file() {
        return Err(Failure::New(
            "Execution.NotFound",
            format!("{Path} is not a file"),
        ));
    }
    let Shown = Located.to_string_lossy();
    let Program = DeviceProgram {
        Name: Name.into(),
        Path: crate::Platform::DisplayPath(&Shown).to_owned(),
        Sha256: Remote::ProgramDigest(&Located).map_err(Fault)?,
        Interpreter: crate::DeviceCapabilities::Interprets(&Located),
    };
    ValidateDocument("DeviceProgram", &json!(Program))
        .map_err(|Error| Failure::New("Request.Invalid", Error))?;
    WithProfile(&StateHome()?, |Record| {
        Record.Programs.retain(|Kept| Kept.Name != Program.Name);
        Record.Programs.push(Program.clone());
        Record.Programs.sort_by(|A, B| A.Name.cmp(&B.Name));
        ((), true)
    })?;
    Ok(Program)
}
/// Removes a registered program; whether there was one.
pub fn Unregister(Name: &str) -> Result<bool> {
    WithProfile(&StateHome()?, |Record| {
        let Before = Record.Programs.len();
        Record.Programs.retain(|Kept| Kept.Name != Name);
        let Removed = Record.Programs.len() != Before;
        (Removed, Removed)
    })
}
/// How other devices reach this one directly: the port it accepts
/// transfers on, any when absent, and the addresses its operator registered.
pub fn Reachable() -> Result<(Option<u16>, Vec<String>)> {
    WithProfile(&StateHome()?, |Record| {
        ((Record.TransferPort, Record.Addresses.clone()), false)
    })
}
/// Fixes the port on which this device accepts direct transfers; `None`
/// lets it take any.
/// Whether this device allows shells.
pub fn ShellAccess() -> Result<bool> {
    WithProfile(&StateHome()?, |Record| (Record.ShellAccess, false))
}
/// Allows or forbids shells on this device; the background connection ends
/// the shells it holds at its next look.
pub fn SetShellAccess(Allowed: bool) -> Result<()> {
    WithProfile(&StateHome()?, |Record| {
        Record.ShellAccess = Allowed;
        ((), true)
    })
}
pub fn SetTransferPort(Port: Option<u16>) -> Result<()> {
    WithProfile(&StateHome()?, |Record| {
        Record.TransferPort = Port.filter(|Port| *Port != 0);
        ((), true)
    })
}
/// An address with a port, as other devices dial it: `host:port` or
/// `[v6]:port`.
fn Dialed(Address: &str) -> Option<String> {
    let Address = Address.trim();
    if let Ok(Socket) = Address.parse::<std::net::SocketAddr>() {
        return Some(Socket.to_string());
    }
    let (Host, Port) = Address.rsplit_once(':')?;
    let Valid = !Host.is_empty()
        && Host.len() <= 253
        && Host
            .chars()
            .all(|Each| Each.is_ascii_alphanumeric() || Each == '.' || Each == '-')
        && Port.parse::<u16>().is_ok_and(|Port| Port != 0);
    Valid.then(|| format!("{}:{Port}", Host.to_ascii_lowercase()))
}
/// Registers an address with a port at which other devices reach this one,
/// such as a port its router forwards or FRP maps.
pub fn RegisterAddress(Address: &str) -> Result<String> {
    let Dialed = Dialed(Address).ok_or_else(|| {
        Failure::New(
            "Request.Invalid",
            format!("{Address} is not an address with a port"),
        )
    })?;
    WithProfile(&StateHome()?, |Record| {
        if !Record.Addresses.contains(&Dialed) {
            Record.Addresses.push(Dialed.clone());
        }
        ((), true)
    })?;
    Ok(Dialed)
}
/// Removes a registered address; whether there was one.
pub fn UnregisterAddress(Address: &str) -> Result<bool> {
    let Dialed = match Dialed(Address) {
        Some(Explicit) => Explicit,
        // A non-dial address is displayed as entered.
        None => Address.trim().into(),
    };
    WithProfile(&StateHome()?, |Record| {
        let Before = Record.Addresses.len();
        Record.Addresses.retain(|Kept| *Kept != Dialed);
        let Removed = Record.Addresses.len() != Before;
        (Removed, Removed)
    })
}
/// What this device reports about itself.
async fn Capabilities(State: PathBuf) -> Result<DeviceCapabilities> {
    tokio::task::spawn_blocking(move || {
        let (Programs, Shells) = WithProfile(&State, |Record| {
            ((Record.Programs.clone(), Record.ShellAccess), false)
        })?;
        Ok(crate::DeviceCapabilities::Report(
            Platform, Programs, Shells,
        ))
    })
    .await
    .map_err(Fault)?
}
pub use crate::Platform::Machine::CurrentFolder;
use crate::Platform::Machine::{Name, Platform};

/// Joins this device to the Host of `operator`, with the operator's key. A
/// device that joined before, or that the Host knew under the ID it gave
/// itself, keeps its ID, number, name and folders, unless `new` asks for
/// another device. The device credential is kept beside the profile.
pub async fn Join(Operator: &Client, New: bool) -> Result<DeviceView> {
    let State = StateHome()?;
    let Server = Operator.Server().to_owned();
    let Rejoin = if New {
        None
    } else {
        WithProfile(&State, |Record| {
            (
                Some(
                    (match Record.Hosts.get(&Server) {
                        Some(Explicit) => Explicit,
                        // An unnamed host is identified by its device id.
                        None => &Record.Id,
                    })
                    .clone(),
                ),
                false,
            )
        })?
    };
    if let Some(Id) = Rejoin.as_deref() {
        Enrollment::CheckLegacy(&State, &Server, Id)?;
    }
    let Meta = Operator.Discover().await.ok();
    let Request = DeviceJoin {
        Name: Name(),
        Platform,
        Rejoin,
        Capabilities: Some(ForHost(Capabilities(State.clone()).await?, Meta.as_ref())),
    };
    let Value = Operator
        .Json(
            &Operation::JoinDevice.Endpoint(&[])?,
            Some(json!(Request)),
            None,
            None,
        )
        .await?;
    ValidateDocument("DeviceJoined", &Value)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    let Joined: DeviceJoined = crate::Wire::Decode(&Value)?;
    let KeyFile = LockPath(&State, &Server, "key");
    match &Joined.Credential {
        Some(Credential) => StoreKey(&KeyFile, Credential)?,
        // The owner of the Host speaks for its devices with its own key.
        None => crate::Profile::RemoveKey(&KeyFile)?,
    }
    let Id = Joined.Device.Id.clone();
    WithProfile(&State, |Record| {
        let Changed = Record.Hosts.get(&Server) != Some(&Id);
        Record.Hosts.insert(Server.clone(), Id.clone());
        ((), Changed)
    })?;
    Ok(Joined.Device)
}
/// The ID of this device on the Host of `operator` and a client that speaks
/// for it with its credential; a device that has not joined joins first.
pub async fn Member(Operator: &Client) -> Result<(String, Client)> {
    if let Some(Id) = Operator.PairedId() {
        return Ok((Id.to_owned(), Operator.clone()));
    }
    let KeyFile = LockPath(&StateHome()?, Operator.Server(), "key");
    let Id = match Identity(Operator)? {
        Some(Id) if KeyFile.exists() => {
            Enrollment::CheckLegacy(&StateHome()?, Operator.Server(), &Id)?;
            Id
        }
        _ => Join(Operator, false).await?.Id,
    };
    let Speaker = match ReadKey(&KeyFile).await {
        Ok(Key) => Operator.Speaking(Key.trim()),
        Err(_) if !KeyFile.exists() => Operator.clone(),
        Err(Error) => return Err(Error),
    };
    Ok((Id, Speaker))
}
/// A report as a Host takes it: an earlier Host does not know the system.
/// A Host that does not describe itself, as over a dedicated endpoint, gets
/// the system.
fn ForHost(
    mut Report: DeviceCapabilities,
    Meta: Option<&ArmillaryProtocol::ProtocolMeta>,
) -> DeviceCapabilities {
    if Meta.is_some_and(|Meta| !crate::Registry::Feature::DeviceSystems.ProvidedBy(Meta)) {
        Report.System = None;
    }
    if Meta.is_some_and(|Meta| !crate::Registry::Feature::DeviceScreens.ProvidedBy(Meta)) {
        Report.ScreenRegistration = None;
    }
    Report
}
/// What one connection has reported to its Host.
pub(crate) struct Reported {
    /// The digest of the report the Host holds.
    Sent: Mutex<Option<String>>,
    /// Whether the Host takes the system of a device. A Host reached over a
    /// dedicated endpoint does not describe itself; when it refuses the
    /// field, the reports of the connection go without it.
    Screens: std::sync::atomic::AtomicBool,
    Systems: std::sync::atomic::AtomicBool,
}
impl Reported {
    pub(crate) async fn For(Device: &Client) -> Self {
        let Meta = Device.Discover().await.ok();
        Self {
            Sent: Mutex::new(None),
            Screens: std::sync::atomic::AtomicBool::new(
                Meta.as_ref()
                    .is_none_or(|Meta| crate::Registry::Feature::DeviceScreens.ProvidedBy(Meta)),
            ),
            Systems: std::sync::atomic::AtomicBool::new(
                Meta.is_none_or(|Meta| crate::Registry::Feature::DeviceSystems.ProvidedBy(&Meta)),
            ),
        }
    }
}
/// Renews the leases of this device. The report of what it has goes with
/// it when it differs from the one the Host holds, else its digest.
async fn Renew(Device: &Client, Id: &str, Reported: &Reported) -> Result<DeviceView> {
    use std::sync::atomic::Ordering::Relaxed;
    let mut Report = Some(Capabilities(StateHome()?).await?);
    loop {
        if !Reported.Screens.load(Relaxed)
            && let Some(Report) = Report.as_mut()
        {
            Report.ScreenRegistration = None;
        }
        if !Reported.Systems.load(Relaxed)
            && let Some(Report) = Report.as_mut()
        {
            Report.System = None;
        }
        let Digest = Report.as_ref().map(crate::DeviceCapabilities::ReportDigest);
        let Changed = Digest.is_some() && *crate::DeviceStateLock(&Reported.Sent) != Digest;
        let Lease = DeviceLease {
            Platform,
            Capabilities: Report.clone().filter(|_| Changed),
            CapabilitiesDigest: Digest.clone(),
        };
        let Value = match Device
            .Json(
                &Operation::RenewDeviceLease.Endpoint(&[("DeviceId", Identifier(Id))])?,
                Some(json!(Lease)),
                None,
                None,
            )
            .await
        {
            Err(Error)
                if Error.Code == "Request.Invalid"
                    && Lease
                        .Capabilities
                        .as_ref()
                        .is_some_and(|Report| Report.ScreenRegistration.is_some()) =>
            {
                Reported.Screens.store(false, Relaxed);
                continue;
            }
            Err(Error)
                if Error.Code == "Request.Invalid"
                    && Lease
                        .Capabilities
                        .as_ref()
                        .is_some_and(|Report| Report.System.is_some()) =>
            {
                Reported.Systems.store(false, Relaxed);
                continue;
            }
            Outcome => Outcome?,
        };
        ValidateDocument("DeviceView", &Value)
            .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
        if Changed {
            *crate::DeviceStateLock(&Reported.Sent) = Digest;
        }
        return crate::Wire::Decode(&Value);
    }
}
/// The folder at `path` as the Host knows it.
pub async fn OpenFolder(Client: &Client, Path: &str) -> Result<ArmillaryProtocol::Folder> {
    let Mode = MountIn(&StateHome()?, Path)?.map_or(FolderMode::ReadWrite, |Mounted| Mounted.Mode);
    let (Id, Device) = Member(Client).await?;
    let mut Body = json!({ "Path": Path });
    // An earlier Host keeps every folder read-write and takes no mode.
    // A Host behind a dedicated endpoint does not describe itself.
    if Device
        .Discover()
        .await
        .ok()
        .is_none_or(|Meta| crate::Registry::Feature::FolderMounts.ProvidedBy(&Meta))
    {
        Body["Mode"] = serde_json::to_value(&Mode)
            .map_err(|Error| Failure::New("Protocol.Invalid", Error.to_string()))?;
    } else if Mode == FolderMode::ReadOnly {
        return Err(Failure::New(
            "Workspace.ReadOnly",
            "The Host keeps no read-only mounts; update the Host first",
        ));
    }
    let Value = Device
        .Json(
            &Operation::OpenFolder.Endpoint(&[("DeviceId", Identifier(&Id))])?,
            Some(Body),
            None,
            None,
        )
        .await?;
    ValidateDocument("Folder", &Value).map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    crate::Wire::Decode(&Value)
}
/// Read-only observations, never candidates for folder or command dispatch.
pub async fn ListSandboxes(Client: &Client) -> Result<ArmillaryProtocol::SandboxList> {
    let Value = Client
        .Json(&Operation::ListSandboxes.Endpoint(&[])?, None, None, None)
        .await?;
    ValidateDocument("SandboxList", &Value)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    crate::Wire::Decode(&Value)
}
pub async fn ListDevices(Client: &Client) -> Result<DeviceList> {
    let Value = Client
        .Json(&Operation::ListDevices.Endpoint(&[])?, None, None, None)
        .await?;
    ValidateDocument("DeviceList", &Value)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    crate::Wire::Decode(&Value)
}
/// What the Host observed on the caller's current dedicated call streams.
pub async fn Connections(Client: &Client) -> Result<ArmillaryProtocol::DeviceConnections> {
    let Value = Client
        .Json(
            &Operation::ListDeviceConnections.Endpoint(&[])?,
            None,
            None,
            None,
        )
        .await?;
    ValidateDocument("DeviceConnections", &Value)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    crate::Wire::Decode(&Value)
}
/// The transfers between the devices of the caller's principal.
pub async fn ListTransfers(Client: &Client) -> Result<ArmillaryProtocol::TransferList> {
    let Value = Client
        .Json(&Operation::ListTransfers.Endpoint(&[])?, None, None, None)
        .await?;
    ValidateDocument("TransferList", &Value)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    crate::Wire::Decode(&Value)
}
/// The path a folder is mounted under: the folder `path` names, or the
/// directory this process runs in.
pub fn MountPath(Path: Option<&str>) -> Result<String> {
    let Named = match Path {
        Some(Path) => std::path::PathBuf::from(Path),
        None => std::env::current_dir()
            .map_err(|Error| Failure::New("Device.Folder", Error.to_string()))?,
    };
    Folder::Open(&Named)
        .map(|Opened| Opened.Path())
        .map_err(|Error| Failure::New("Device.Folder", format!("{}: {Error}", Named.display())))
}
/// Mounts a folder in `mode` here and on the Host, under `name` when one is given.
pub async fn Mount(
    Client: &Client,
    Path: &str,
    Mode: FolderMode,
    Name: Option<&str>,
) -> Result<ArmillaryProtocol::Folder> {
    let Before = MountIn(&StateHome()?, Path)?;
    MountFolder(Path, Mode.clone())?;
    let Opened = match OpenFolder(Client, Path).await {
        Ok(Opened) => Opened,
        Err(Error) => {
            // The device keeps what it had when the Host did not take the mount.
            match Before {
                Some(Before) => MountFolder(Path, Before.Mode)?,
                None => {
                    UnmountFolder(Path)?;
                }
            }
            return Err(Error);
        }
    };
    let Some(Name) = Name else {
        return Ok(Opened);
    };
    let Value = Client
        .Json(
            &Operation::NameFolder.Endpoint(&[
                ("DeviceId", Identifier(&Opened.DeviceId)),
                ("FolderId", Identifier(&Opened.Id)),
            ])?,
            Some(json!({ "Name": Name })),
            None,
            None,
        )
        .await?;
    ValidateDocument("Folder", &Value).map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    crate::Wire::Decode(&Value)
}
/// Unmounts a folder on the Host and then here; whether either mounted it.
/// The Host keeps the folder with its Sessions, and may mount it again. The
/// device keeps its mount when the Host refuses, as while Sessions run there.
pub async fn Unmount(Client: &Client, Path: &str) -> Result<bool> {
    let mut Kept = false;
    if let Some(Id) = Identity(Client)? {
        let Found = ListDevices(Client)
            .await?
            .Items
            .into_iter()
            .filter(|Device| Device.Id == Id)
            .flat_map(|Device| Device.Folders)
            .find(|Folder| Folder.Path == Path && Folder.Unmounted.is_none());
        if let Some(Found) = Found {
            Client
                .Json(
                    &Operation::UnmountFolder.Endpoint(&[
                        ("DeviceId", Identifier(&Id)),
                        ("FolderId", Identifier(&Found.Id)),
                    ])?,
                    None,
                    None,
                    None,
                )
                .await?;
            Kept = true;
        }
    }
    Ok(SetAside(Path)? || Kept)
}
/// Withdraws the mounts of this device that the Host no longer keeps, as when
/// its operator unmounted them in the console; the paths withdrawn.
pub async fn Reconcile(Client: &Client, State: &Path) -> Result<Vec<String>> {
    let Some(Id) = Identity(Client)? else {
        return Ok(Vec::new());
    };
    if Client
        .Discover()
        .await
        .ok()
        .is_some_and(|Meta| !crate::Registry::Feature::FolderMounts.ProvidedBy(&Meta))
    {
        return Ok(Vec::new());
    }
    let Devices = ListDevices(Client).await?;
    let Some(Device) = Devices.Items.iter().find(|Device| Device.Id == Id) else {
        return Ok(Vec::new());
    };
    let (Unmounted, Mounted): (Vec<_>, Vec<_>) = Device
        .Folders
        .iter()
        .partition(|Folder| Folder.Unmounted == Some(true));
    let Paths = |Folders: Vec<&ArmillaryProtocol::DeviceFolder>| -> Vec<String> {
        Folders
            .into_iter()
            .map(|Folder| Folder.Path.clone())
            .collect()
    };
    Withdraw(State, &Paths(Mounted), &Paths(Unmounted))
}
/// Whether the Host keeps the folder at `path` of this device; it forgets
/// the folders its operator deletes, which are then allowed again.
pub async fn HostKeeps(Client: &Client, Path: &str) -> Result<bool> {
    let Some(Id) = Identity(Client)? else {
        return Ok(false);
    };
    Ok(ListDevices(Client)
        .await?
        .Items
        .iter()
        .filter(|Device| Device.Id == Id)
        .flat_map(|Device| &Device.Folders)
        .any(|Folder| Folder.Path == Path && Folder.Unmounted.is_none()))
}
/// Gives this device another name on the Host.
pub async fn Rename(Client: &Client, Name: &str) -> Result<ArmillaryProtocol::DeviceView> {
    let (Id, _) = Member(Client).await?;
    let Value = Client
        .Json(
            &Operation::UpdateDevice.Endpoint(&[("DeviceId", Identifier(&Id))])?,
            Some(json!({ "Name": Name })),
            None,
            None,
        )
        .await?;
    ValidateDocument("DeviceView", &Value)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    crate::Wire::Decode(&Value)
}
pub async fn Revoke(Client: &Client, Id: &str) -> Result<DeviceView> {
    let Value = Client
        .Json(
            &Operation::RevokeDevice.Endpoint(&[("DeviceId", Identifier(Id))])?,
            None,
            None,
            None,
        )
        .await?;
    ValidateDocument("DeviceView", &Value)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    crate::Wire::Decode(&Value)
}
pub async fn Forget(Client: &Client, Id: &str) -> Result<()> {
    Client
        .Json(
            &Operation::DeleteDevice.Endpoint(&[("DeviceId", Identifier(Id))])?,
            None,
            None,
            None,
        )
        .await?;
    Ok(())
}

/// The connection of this device, kept until this is dropped.
pub struct Connection {
    /// Whether this device is connected, by this process or another.
    pub Online: watch::Receiver<bool>,
    /// The fault that ended this device's membership until its operator
    /// joins it again: one of `MembershipFaults`.
    pub Excluded: watch::Receiver<Option<Failure>>,
    Worker: Arc<Worker>,
    Task: JoinHandle<()>,
}
impl Connection {
    /// Whether no call runs in this process.
    pub fn Idle(&self) -> bool {
        self.Worker.Running().is_empty()
    }
}
impl Drop for Connection {
    fn drop(&mut self) {
        self.Task.abort();
    }
}
/// The file in `State` that stands for a right concerning the connection to `Server`.
fn LockPath(State: &Path, Server: &str, Kind: &str) -> PathBuf {
    State.join(format!(
        "device-{:.16}.{Kind}",
        format!("{:x}", sha2::Sha256::digest(Server.as_bytes()))
    ))
}
/// The right of one process to be the background process that connects this device to a Host.
pub struct Background {
    _Lease: std::fs::File,
}
impl Background {
    /// Dedicated nodes never read or change the operator's background preference.
    pub fn EnableMember(Identity: &str, On: bool) -> Result<()> {
        let Disabled = LockPath(&StateHome()?, Identity, "disabled");
        if On {
            match std::fs::remove_file(Disabled) {
                Err(Error) if Error.kind() != std::io::ErrorKind::NotFound => Err(Fault(Error)),
                _ => Ok(()),
            }
        } else {
            crate::Durable::ReplaceFile(&Disabled, b"").map_err(Fault)
        }
    }
    pub fn MemberEnabled(Identity: &str) -> Result<bool> {
        Ok(!LockPath(&StateHome()?, Identity, "disabled")
            .try_exists()
            .map_err(Fault)?)
    }

    /// Takes the right, unless another process has it.
    pub fn Take(Server: &str) -> Result<Option<Self>> {
        let State = StateHome()?;
        std::fs::create_dir_all(&State).map_err(Fault)?;
        Ok(Lease(&LockPath(&State, Server, "background")).map(|_Lease| Self { _Lease }))
    }
}
/// Connects this device. With a background process starting, that one is given the time to connect it first.
pub fn Connect(Client: Client, Server: &str, AfterBackground: bool) -> Result<Connection> {
    let State = StateHome()?;
    let Config = ConfigHome()?;
    let Paired = Client.PairedId().is_some();
    let Lock = LockPath(
        &State,
        if Paired { Server } else { Client.Server() },
        "lock",
    );
    let mut Exclusive = if Paired {
        let Held = Lease(&Lock).ok_or_else(Enrollment::Busy)?;
        Enrollment::CheckCurrent(&State, Server, &Client)?;
        Some(Held)
    } else {
        None
    };
    let Ledger = Arc::new(Ledger::Open(&State).map_err(Fault)?);
    let (Told, Online) = watch::channel(false);
    let (Exclude, Excluded) = watch::channel(None);
    let Worker = Arc::new(Worker {
        Operator: Client,
        Member: Mutex::default(),
        Ledger,
        Config,
        State,
        Running: Mutex::default(),
    });
    let Kept = Worker.clone();
    let Since = tokio::time::Instant::now();
    let Task = tokio::spawn(async move {
        loop {
            let Waiting = AfterBackground && Since.elapsed() < BackgroundStart;
            if (!Waiting || Paired)
                && let Some(_Lease) = Exclusive.take().or_else(|| Lease(&Lock))
            {
                // This process connects from here on.
                loop {
                    // A connection that ended is made again.
                    let Ended = Worker.Serve(&Told, &Exclude).await;
                    Told.send_replace(false);
                    if let Err(Error) = &Ended
                        && ((Paired && !Error.Disconnected()) || Error.Code == "Device.Moved")
                    {
                        Exclude.send_replace(Some(Error.clone()));
                        return;
                    }
                    let Membership = Ended
                        .err()
                        .filter(|Error| MembershipFaults.contains(&Error.Code.as_str()));
                    let Wait = if Membership.is_some() {
                        Readmission
                    } else {
                        Retry
                    };
                    Exclude.send_replace(Membership);
                    tokio::time::sleep(Wait).await;
                }
            }
            // Another process of this device holds the connection.
            let Id = Identity(&Worker.Operator).ok().flatten();
            let Connected = ListDevices(&Worker.Operator).await.is_ok_and(|List| {
                List.Items
                    .iter()
                    .any(|Device| Some(&Device.Id) == Id.as_ref() && Device.Online)
            });
            Told.send_replace(Connected);
            tokio::time::sleep(if Waiting && !Connected {
                BackgroundPoll
            } else {
                Retry
            })
            .await;
        }
    });
    Ok(Connection {
        Online,
        Excluded,
        Worker: Kept,
        Task,
    })
}
/// The right of one process to connect this device.
fn Lease(Path: &Path) -> Option<std::fs::File> {
    let File = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(Path)
        .ok()?;
    File.try_lock().ok()?;
    Some(File)
}

struct Worker {
    /// The operator's client, which joins this device.
    Operator: Client,
    /// The ID of this device and the client that speaks for it, once joined.
    Member: Mutex<Option<(String, Client)>>,
    Ledger: Arc<Ledger>,
    /// Where the operator's own skills are.
    Config: PathBuf,
    /// Where what file changes replaced is kept.
    State: PathBuf,
    /// The calls that are running, by ID.
    Running: Mutex<HashMap<String, Arc<Notify>>>,
}
impl Worker {
    fn Running(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Notify>>> {
        crate::DeviceStateLock(&self.Running)
    }
    /// Holds one stream of calls until it ends.
    async fn Serve(
        self: &Arc<Self>,
        Online: &watch::Sender<bool>,
        Excluded: &watch::Sender<Option<Failure>>,
    ) -> Result<()> {
        let (Id, Device) = Member(&self.Operator).await?;
        *crate::DeviceStateLock(&self.Member) = Some((Id.clone(), Device.clone()));
        // The terminal's stop requests for background commands.
        crate::Project::FolderWorkspace::Processes::Watch();
        // Each connection reports what this device has once in full.
        let Reported = Arc::new(Reported::For(&Device).await);
        Renew(&Device, &Id, &Reported).await?;
        // Folders the Host's operator unmounted are no longer allowed here.
        if let Err(Error) = Reconcile(&self.Operator, &self.State).await {
            crate::Diagnostic(format_args!("Device reconciliation failed: {}", Error.Code));
        }
        let mut Stream = Device.DeviceCalls(&Id, &Name()).await?;
        Excluded.send_replace(None);
        Online.send_replace(true);
        // A lease can still renew while the inbound stream is blackholed.
        // Keep a single read deadline alive across every renewal.
        let Calls = async {
            let mut Decoder = FrameDecoder::default();
            while let Some(Chunk) =
                crate::Ports::StreamChunk(&mut Stream, crate::Ports::StreamIdleLimit).await?
            {
                for Frame in Decoder.Push(Chunk.as_ref())? {
                    ValidateDocument("DeviceCall", &Frame.Data)
                        .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                    self.Receive(crate::Wire::Decode(&Frame.Data)?);
                }
            }
            Ok(())
        };
        tokio::select! {
            Result = Calls => Result,
            Result = self.KeepLease(Device, Id, Reported) => Result,
        }
    }

    async fn KeepLease(&self, Device: Client, Id: String, Reported: Arc<Reported>) -> Result<()> {
        let mut Beat =
            tokio::time::interval_at(tokio::time::Instant::now() + BeatInterval, BeatInterval);
        loop {
            Beat.tick().await;
            let (Operator, State) = (self.Operator.clone(), self.State.clone());
            tokio::spawn(async move {
                if let Err(Error) = Reconcile(&Operator, &State).await {
                    crate::Diagnostic(format_args!("Device reconciliation failed: {}", Error.Code));
                }
            });
            if Device.PairedId().is_some() {
                Renew(&Device, &Id, &Reported).await?;
                continue;
            }
            let (Device, Id, Reported) = (Device.clone(), Id.clone(), Reported.clone());
            tokio::spawn(async move {
                // A Host that did not hear this ends the stream.
                if let Err(Error) = Renew(&Device, &Id, &Reported).await {
                    crate::Diagnostic(format_args!("Device renewal failed: {}", Error.Code));
                }
            });
        }
    }
    fn Receive(self: &Arc<Self>, Call: DeviceCall) {
        if Call.Kind == DeviceCallKind::Phone {
            return;
        }
        let mut Running = self.Running();
        if Call.Kind == DeviceCallKind::Cancel {
            if let Some(Cancel) = Running.get(&Call.Id) {
                Cancel.notify_one();
            }
            return;
        }
        if Call.Kind == DeviceCallKind::Observe {
            let Job = Call.Call.as_ref().map(|Asked| Asked.Id.clone());
            let Reply = DeviceReply {
                Context: None,
                Preview: None,
                Result: None,
                Fault: None,
                Running: Some(Job.is_some_and(|Job| Running.contains_key(&Job))),
                Transfer: None,
                Shell: None,
                Shells: None,
            };
            drop(Running);
            let Worker = self.clone();
            tokio::spawn(async move { Worker.Answer(&Call.Id, &Reply).await });
            return;
        }
        // Shells answer at once, many at a time; a read may wait a little.
        if Call.Kind == DeviceCallKind::Shell {
            drop(Running);
            let Worker = self.clone();
            tokio::spawn(async move {
                let State = Worker.State.clone();
                // Grant shell access only on an explicit, successfully loaded opt-in.
                let Allowed = matches!(
                    tokio::task::spawn_blocking(move || {
                        WithProfile(&State, |Record| (Record.ShellAccess, false))
                    })
                    .await,
                    Ok(Ok(true))
                );
                let Reply = crate::DeviceShells::Perform(Call.Call, Allowed).await;
                Worker.Answer(&Call.Id, &Reply).await;
            });
            return;
        }
        // A call that is sent again while it runs is answered once.
        if Running.contains_key(&Call.Id) {
            return;
        }
        let Cancel = Arc::new(Notify::new());
        Running.insert(Call.Id.clone(), Cancel.clone());
        drop(Running);
        let Worker = self.clone();
        tokio::spawn(async move {
            let Id = Call.Id.clone();
            let Recorded = Call.Kind == DeviceCallKind::Recall
                || (Call.Kind == DeviceCallKind::Invoke && Call.Preview.is_some());
            let Screen = Call.Kind == DeviceCallKind::Screen;
            let Reply = Worker.Perform(Call, Cancel).await;
            if Recorded {
                // A Recall during execution shares this answer. After execution
                // the new stream can read the receipt even if delivery is stuck.
                Worker.Running().remove(&Id);
            }
            if Screen {
                // A frame belongs only to this live request. Never queue it for reconnect.
                drop(tokio::time::timeout(Retry, Worker.Answer(&Id, &Reply)).await);
            } else {
                Worker.Answer(&Id, &Reply).await;
            }
            if !Recorded {
                Worker.Running().remove(&Id);
            }
        });
    }
    async fn Perform(&self, Request: DeviceCall, Cancel: Arc<Notify>) -> DeviceReply {
        if Request.Kind == DeviceCallKind::Screen {
            let Member = crate::DeviceStateLock(&self.Member)
                .as_ref()
                .map(|(Id, _)| Id.clone());
            if let (Some(Device), Some(Call)) = (Member, Request.Call.as_ref())
                && Request.Id == Call.Id
                && Request.Path.is_none()
                && Request.Preview.is_none()
                && Request.Project.is_none()
                && let Some(Result) = tokio::select! {
                    _ = Cancel.notified() => None,
                    Reply = crate::Screens::Node::Execute(&Device, &self.State, Call) => Some(Reply),
                }
            {
                return FolderWorkspace::Reply(
                    Result.map(|Content| FolderWorkspace::Answer(Call, Content)),
                );
            }
            return FolderWorkspace::Reply(Err(FolderWorkspace::Fault(
                "Phone.Offline",
                "Screen unavailable",
            )));
        }
        if Request.Kind == DeviceCallKind::SandboxExport {
            #[cfg(target_os = "linux")]
            if let (Some(Root), Some(Call)) = (&Request.Path, &Request.Call)
                && Call.Name == "SandboxExport"
                && Call.Id == Request.Id
                && Request.Preview.is_none()
                && matches!(AllowedInProfile(&self.State, Root), Ok(true))
                && ValidateDocument("SandboxExportFile", &Call.Arguments).is_ok()
                && let Ok(File) = serde_json::from_value::<ArmillaryProtocol::SandboxExportFile>(
                    Call.Arguments.clone(),
                )
            {
                use base64::{Engine, engine::general_purpose::STANDARD};
                let Path = Path::new(Root).to_owned();
                if let Ok(Ok(Folder)) =
                    tokio::task::spawn_blocking(move || Folder::Open(&Path)).await
                    && Folder.Path() == *Root
                {
                    return FolderWorkspace::Reply(
                        Folder
                            .SandboxExport(File.Path, File.Size, File.Sha256)
                            .await
                            .map(|Bytes| {
                                FolderWorkspace::Answer(Call, json!(STANDARD.encode(Bytes)))
                            }),
                    );
                }
            }
            return FolderWorkspace::Reply(Err(FolderWorkspace::Fault(
                "Workspace.PathDenied",
                "No matching workspace",
            )));
        }
        if Request.Kind == DeviceCallKind::Recall {
            return self.Ledger.Recall(&Request.Id);
        }
        let Refuse = |Code: &str, Message: String| {
            FolderWorkspace::Reply(Err(FolderWorkspace::Fault(Code, Message)))
        };
        if Request
            .Call
            .as_ref()
            .is_some_and(|Call| Call.Name == Remote::Kind)
        {
            return Box::pin(self.Remote(Request, Cancel)).await;
        }
        if Request
            .Call
            .as_ref()
            .is_some_and(|Call| Call.Name == crate::DeviceTransfers::Kind)
        {
            return self.Transfer(Request, Cancel).await;
        }
        let Some(Path) = Request.Path else {
            return Refuse("Request.Invalid", "The call names no folder".into());
        };
        match MountIn(&self.State, &Path) {
            Ok(Some(Mounted)) => {
                // A read-only mount takes no change and runs no command.
                if Mounted.Mode == FolderMode::ReadOnly
                    && Request
                        .Call
                        .as_ref()
                        .is_some_and(|Call| Changes(&Call.Name))
                {
                    return Refuse("Workspace.ReadOnly", format!("{Path} is mounted read-only"));
                }
            }
            Ok(None) => {
                return Refuse(
                    "Workspace.Folder",
                    format!("The operator of this device has not allowed Sessions in {Path}"),
                );
            }
            Err(Error) => return Refuse(&Error.Code, Error.Details),
        }
        if Request.Kind == DeviceCallKind::Describe {
            let Config = self.Config.clone();
            let Project = Request.Project.clone();
            let Described = tokio::task::spawn_blocking(move || {
                FolderWorkspace::Context(Path::new(&Path), &Config, Project.as_ref())
            });
            return match Described.await {
                Ok(Ok(Context)) => DeviceReply {
                    Context: Some(Context),
                    Preview: None,
                    Result: None,
                    Fault: None,
                    Running: None,
                    Transfer: None,
                    Shell: None,
                    Shells: None,
                },
                Ok(Err(Error)) => Refuse("Workspace.Missing", Error.to_string()),
                Err(Error) => Refuse("Tool.Join", Error.to_string()),
            };
        }
        let Some(Call) = Request.Call else {
            return Refuse("Request.Invalid", "The call names no tool".into());
        };
        let Folder = match Folder::Open(Path::new(&Path)) {
            Ok(Folder) => Arc::new(Folder.Keeping(&self.State)),
            Err(Error) => return Refuse("Workspace.Missing", Error.to_string()),
        };
        if Request.Kind == DeviceCallKind::Prepare {
            return match tokio::task::spawn_blocking(move || Folder.Prepare(&Call)).await {
                Ok(Ok(Preview)) => DeviceReply {
                    Context: None,
                    Preview: Some(Preview),
                    Result: None,
                    Fault: None,
                    Running: None,
                    Transfer: None,
                    Shell: None,
                    Shells: None,
                },
                Ok(Err(Fault)) => FolderWorkspace::Reply(Err(Fault)),
                Err(Error) => Refuse("Tool.Join", Error.to_string()),
            };
        }
        if Call.Name == "EditorDiagnostics" {
            let Outcome = crate::EditorBridge::Diagnostics(Path::new(&Path), &Call.Arguments).await;
            return FolderWorkspace::Reply(
                Outcome
                    .map(|Content| FolderWorkspace::Answer(&Call, Content))
                    .map_err(|Error| FolderWorkspace::Fault("Editor.Unavailable", Error.Details)),
            );
        }
        let Driver = Box::pin(
            Folder.Invoke(Call.clone(), Request.Preview.clone(), async move {
                Cancel.notified().await
            }),
        );
        if Request.Preview.is_some() || Call.Name == "PushNotification" {
            Box::pin(
                self.Ledger
                    .Dispatch(&Request.Id, &Call, Request.Preview.as_ref(), Driver),
            )
            .await
        } else {
            Driver.await
        }
    }
    /// This device's end of a transfer: its preview, or its run until done.
    async fn Transfer(&self, Request: DeviceCall, Cancel: Arc<Notify>) -> DeviceReply {
        let Refuse = |Code: &str, Message: String| {
            FolderWorkspace::Reply(Err(FolderWorkspace::Fault(Code, Message)))
        };
        let Some(Call) = Request.Call else {
            return Refuse("Request.Invalid", "The call names no tool".into());
        };
        let Places = match WithProfile(&self.State, |Record| {
            (
                (
                    Record
                        .Folders
                        .iter()
                        .map(|Folder| Folder.Path.clone())
                        .collect::<Vec<_>>(),
                    Record
                        .Folders
                        .iter()
                        .filter(|Folder| Folder.Mode == FolderMode::ReadOnly)
                        .map(|Folder| Folder.Path.clone())
                        .collect::<Vec<_>>(),
                    Record.TransferPort,
                    Record.Addresses.clone(),
                ),
                false,
            )
        }) {
            Ok((Folders, ReadOnly, Port, Addresses)) => crate::DeviceTransfers::Places {
                State: self.State.clone(),
                Folders,
                ReadOnly,
                Port,
                Addresses,
            },
            Err(Error) => return Refuse(&Error.Code, Error.Details),
        };
        match Request.Kind {
            DeviceCallKind::Prepare => {
                match tokio::task::spawn_blocking(move || {
                    crate::DeviceTransfers::Prepare(&Places, &Call)
                })
                .await
                {
                    Ok(Ok(Side)) => DeviceReply {
                        Context: None,
                        Preview: None,
                        Result: None,
                        Fault: None,
                        Running: None,
                        Transfer: Some(Side),
                        Shell: None,
                        Shells: None,
                    },
                    Ok(Err(Fault)) => FolderWorkspace::Reply(Err(Fault)),
                    Err(Error) => Refuse("Tool.Join", Error.to_string()),
                }
            }
            DeviceCallKind::Run => {
                let Member = crate::DeviceStateLock(&self.Member).clone();
                let Some((Device, Speaker)) = Member else {
                    return Refuse("Device.Revoked", "This device has not joined".into());
                };
                let (Stop, Stopped) = watch::channel(false);
                let Watcher = tokio::spawn(async move {
                    Cancel.notified().await;
                    Stop.send_replace(true);
                });
                let Outcome =
                    crate::DeviceTransfers::Run(&Places, &Speaker, &Device, &Call, Stopped).await;
                Watcher.abort();
                FolderWorkspace::Reply(Outcome)
            }
            _ => Refuse("Request.Invalid", "A transfer is prepared or run".into()),
        }
    }
    /// A remote command: its preview, or its run, once per Job.
    async fn Remote(&self, Request: DeviceCall, Cancel: Arc<Notify>) -> DeviceReply {
        let Refuse = |Code: &str, Message: String| {
            FolderWorkspace::Reply(Err(FolderWorkspace::Fault(Code, Message)))
        };
        let Some(Call) = Request.Call else {
            return Refuse("Request.Invalid", "The call names no tool".into());
        };
        if let Some(Path) = &Request.Path {
            match MountIn(&self.State, Path) {
                Ok(Some(Mounted)) if Mounted.Mode == FolderMode::ReadOnly => {
                    return Refuse("Workspace.ReadOnly", format!("{Path} is mounted read-only"));
                }
                Ok(Some(_)) => {}
                Ok(None) => {
                    return Refuse(
                        "Workspace.Folder",
                        format!("The operator of this device has not allowed Sessions in {Path}"),
                    );
                }
                Err(Error) => return Refuse(&Error.Code, Error.Details),
            }
        }
        let Programs = match ProgramsIn(&self.State) {
            Ok(Programs) => Programs,
            Err(Error) => return Refuse(&Error.Code, Error.Details),
        };
        match Request.Kind {
            DeviceCallKind::Prepare => {
                let Place = Request
                    .Path
                    .as_ref()
                    .map_or_else(|| "Job".into(), Clone::clone);
                let Prepared =
                    tokio::task::spawn_blocking(move || Remote::Prepare(&Programs, &Place, &Call))
                        .await;
                match Prepared {
                    Ok(Ok(Preview)) => DeviceReply {
                        Context: None,
                        Preview: Some(Preview),
                        Result: None,
                        Fault: None,
                        Running: None,
                        Transfer: None,
                        Shell: None,
                        Shells: None,
                    },
                    Ok(Err(Fault)) => FolderWorkspace::Reply(Err(Fault)),
                    Err(Error) => Refuse("Tool.Join", Error.to_string()),
                }
            }
            DeviceCallKind::Run => {
                let Some(Preview) = Request.Preview else {
                    return Refuse(
                        "Tool.PreviewRequired",
                        "A remote command requires its approved preview".into(),
                    );
                };
                // The Job runs once; a repeated call is answered with its outcome.
                self.Ledger
                    .Dispatch(&Request.Id, &Call, Some(&Preview), async {
                        let Root = match &Request.Path {
                            Some(Path) => PathBuf::from(Path),
                            None => self.State.join("jobs").join(&Request.Id),
                        };
                        match std::fs::create_dir_all(&Root) {
                            Ok(()) => FolderWorkspace::Reply(
                                Remote::Run(&Programs, &Root, &Call, &Preview, async move {
                                    Cancel.notified().await
                                })
                                .await,
                            ),
                            Err(Error) => Refuse("Workspace.Missing", Error.to_string()),
                        }
                    })
                    .await
            }
            _ => Refuse(
                "Request.Invalid",
                "A remote command is prepared or run".into(),
            ),
        }
    }
    async fn Answer(&self, Id: &str, Reply: &DeviceReply) {
        let Member = crate::DeviceStateLock(&self.Member).clone();
        let Some((Device, Speaker)) = Member else {
            return;
        };
        let Send = async {
            loop {
                let Endpoint = Operation::ReplyDeviceCall.Endpoint(&[
                    ("DeviceId", Identifier(&Device)),
                    ("CallId", Identifier(Id)),
                ]);
                let Ok(Endpoint) = Endpoint else { return };
                match Speaker
                    .Json(&Endpoint, Some(json!(Reply)), None, None)
                    .await
                {
                    Err(Error) if Error.Disconnected() => tokio::time::sleep(Retry).await,
                    // Delivered, or the Host no longer waits for it.
                    _ => return,
                }
            }
        };
        // A Host that comes back later asks again.
        if tokio::time::timeout(Answer, Send).await.is_err() {
            crate::Diagnostic(format_args!(
                "Timed operation exceeded its settlement period at {}:{}",
                file!(),
                line!()
            ));
        }
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[tokio::test]
    async fn ReconnectedFolderWorkerReplaysTheWriteAfterALostReply() {
        let Profile = tempfile::tempdir().unwrap();
        let Workspace = tempfile::tempdir().unwrap();
        let PathName = Workspace.path().to_str().unwrap();
        WithProfile(Profile.path(), |Record| {
            Record.Folders.push(Mount {
                Path: PathName.to_owned(),
                Mode: FolderMode::ReadWrite,
            });
            ((), true)
        })
        .unwrap();
        let OpenWorker = || Worker {
            Operator: Client::WithKey("http://127.0.0.1:1", "Fixture").unwrap(),
            Member: Mutex::default(),
            Ledger: Arc::new(Ledger::Open(Profile.path()).unwrap()),
            Config: Profile.path().to_owned(),
            State: Profile.path().to_owned(),
            Running: Mutex::default(),
        };
        let mut Request: DeviceCall = serde_json::from_value(serde_json::json!({
            "Id": "accepted-write", "Kind": "Prepare", "Path": PathName,
            "Call": {"Id": "tool-call", "Name": "Write", "Arguments": {
                "Path": "accepted.txt", "ExpectedVersion": "Missing", "Content": "Approved"
            }}
        }))
        .unwrap();
        let Worker = OpenWorker();
        let Preview = Worker
            .Perform(Request.clone(), Arc::new(Notify::new()))
            .await;
        Request.Preview = Some(Preview.Preview.expect("file preview"));
        Request.Kind = DeviceCallKind::Invoke;
        let First = Worker
            .Perform(Request.clone(), Arc::new(Notify::new()))
            .await;
        assert!(
            First.Result.as_ref().is_some_and(|Result| !Result.IsError),
            "{First:?}"
        );
        drop(Worker);
        let FileName = Workspace.path().join("accepted.txt");
        assert_eq!(std::fs::read_to_string(&FileName).unwrap(), "Approved");
        std::fs::write(&FileName, "later change").unwrap();
        let Recall = |Id: &str| DeviceCall {
            Project: None,
            Id: Id.into(),
            Kind: DeviceCallKind::Recall,
            Path: None,
            Call: None,
            Preview: None,
        };
        let Reopened = OpenWorker();
        assert_eq!(
            Reopened
                .Perform(Recall(&Request.Id), Arc::new(Notify::new()))
                .await,
            First
        );
        Reopened.Ledger.Begin("interrupted").unwrap();
        let Unknown = Reopened
            .Perform(Recall("interrupted"), Arc::new(Notify::new()))
            .await;
        assert_eq!(Unknown.Fault.unwrap().Unknown, Some(true));
        let Denied = Reopened
            .Perform(Recall("missing"), Arc::new(Notify::new()))
            .await;
        assert_eq!(Denied.Fault.as_ref().unwrap().Code, "Workspace.Offline");
        let mut Late = Request.clone();
        Late.Id = "missing".into();
        assert_eq!(
            OpenWorker().Perform(Late, Arc::new(Notify::new())).await,
            Denied
        );
        assert_eq!(
            OpenWorker().Perform(Request, Arc::new(Notify::new())).await,
            First
        );
        assert_eq!(std::fs::read_to_string(FileName).unwrap(), "later change");
    }

    #[tokio::test]
    async fn AReadOnlyMountReadsAndRefusesEveryChange() {
        let Profile = tempfile::tempdir().unwrap();
        let Workspace = tempfile::tempdir().unwrap();
        let PathName = Workspace.path().to_str().unwrap();
        std::fs::write(Workspace.path().join("kept.txt"), "kept").unwrap();
        std::fs::write(
            Profile.path().join("device.json"),
            serde_json::to_vec(&serde_json::json!({
                "Id": "Pc", "Folders": ["/elsewhere", {"Path": PathName, "Mode": "ReadOnly"}]
            }))
            .unwrap(),
        )
        .unwrap();
        assert_eq!(
            MountIn(Profile.path(), "/elsewhere").unwrap().unwrap().Mode,
            FolderMode::ReadWrite
        );
        let Worker = Worker {
            Operator: Client::WithKey("http://127.0.0.1:1", "Fixture").unwrap(),
            Member: Mutex::default(),
            Ledger: Arc::new(Ledger::Open(Profile.path()).unwrap()),
            Config: Profile.path().to_owned(),
            State: Profile.path().to_owned(),
            Running: Mutex::default(),
        };
        let Call = |Name: &str, Arguments: serde_json::Value| -> DeviceCall {
            serde_json::from_value(serde_json::json!({
                "Id": format!("call-{Name}"), "Kind": "Prepare", "Path": PathName,
                "Call": {"Id": "tool-call", "Name": Name, "Arguments": Arguments}
            }))
            .unwrap()
        };
        for (Name, Arguments) in [
            (
                "Write",
                serde_json::json!({"Path": "new.txt", "ExpectedVersion": "Missing", "Content": "x"}),
            ),
            (
                "Edit",
                serde_json::json!({"Path": "kept.txt", "OldString": "kept", "NewString": "changed"}),
            ),
            ("Exec", serde_json::json!({"Command": "touch new.txt"})),
        ] {
            let Reply = Worker
                .Perform(Call(Name, Arguments), Arc::new(Notify::new()))
                .await;
            assert_eq!(
                Reply.Fault.as_ref().map(|Fault| Fault.Code.as_str()),
                Some("Workspace.ReadOnly"),
                "{Name}: {Reply:?}"
            );
        }
        let mut Read = Call("Read", serde_json::json!({"Path": "kept.txt"}));
        Read.Kind = DeviceCallKind::Invoke;
        let Reply = Worker.Perform(Read, Arc::new(Notify::new())).await;
        assert!(
            Reply.Result.as_ref().is_some_and(|Result| !Result.IsError),
            "{Reply:?}"
        );
        assert!(!Workspace.path().join("new.txt").exists());
        assert_eq!(
            std::fs::read_to_string(Workspace.path().join("kept.txt")).unwrap(),
            "kept"
        );
    }

    #[test]
    fn ConcurrentClientsKeepTheSameIdentityAndAllAllowedFolders() {
        let State = tempfile::tempdir().unwrap();
        let PathName = State.path().join("device.json");
        std::fs::write(
            State.path().join("computer.json"),
            br#"{"id":"OldPc","folders":["Mixed/Folder"]}"#,
        )
        .unwrap();
        std::thread::scope(|Scope| {
            let Workers: Vec<_> = (0..4)
                .map(|Number| {
                    let Directory = State.path();
                    Scope.spawn(move || {
                        WithProfile(Directory, |Profile| {
                            Profile.Folders.push(Mount {
                                Path: format!("Folder{Number}"),
                                Mode: FolderMode::ReadWrite,
                            });
                            (Profile.Id.clone(), true)
                        })
                        .unwrap()
                    })
                })
                .collect();
            for Worker in Workers {
                assert_eq!(Worker.join().unwrap(), "OldPc");
            }
        });
        let Saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&PathName).unwrap()).unwrap();
        assert_eq!(Saved["Id"], "OldPc");
        // A path of an earlier profile is written back as a read-write mount.
        assert_eq!(
            Saved["Folders"][0],
            serde_json::json!({"Path": "Mixed/Folder", "Mode": "ReadWrite"})
        );
        assert_eq!(Saved["Folders"].as_array().unwrap().len(), 5);
        assert!(Saved.get("id").is_none());
        std::fs::write(&PathName, br#"{"Id":"a","id":"b","Folders":[]}"#).unwrap();
        assert!(WithProfile(State.path(), |_| ((), false)).is_err());
    }

    fn Fixture(Profile: &Path) -> Worker {
        Worker {
            Operator: Client::WithKey("http://127.0.0.1:1", "Fixture").unwrap(),
            Member: Mutex::default(),
            Ledger: Arc::new(Ledger::Open(Profile).unwrap()),
            Config: Profile.to_owned(),
            State: Profile.to_owned(),
            Running: Mutex::default(),
        }
    }
    /// Registers `path` under `name` in the profile at `state`, as `Register` does.
    fn Registered(State: &Path, Name: &str, Path: &Path) -> DeviceProgram {
        let Located = std::fs::canonicalize(Path).unwrap();
        let Program = DeviceProgram {
            Name: Name.into(),
            Path: Located.to_string_lossy().into_owned(),
            Sha256: Remote::ProgramDigest(&Located).unwrap(),
            Interpreter: crate::DeviceCapabilities::Interprets(&Located),
        };
        WithProfile(State, |Record| {
            Record.Programs.retain(|Kept| Kept.Name != Program.Name);
            Record.Programs.push(Program.clone());
            ((), true)
        })
        .unwrap();
        Program
    }
    fn RegisterShell(Profile: &Path) -> DeviceProgram {
        #[cfg(windows)]
        let Shell = std::path::PathBuf::from(std::env::var_os("COMSPEC").unwrap());
        #[cfg(not(windows))]
        let Shell = PathBuf::from("/bin/sh");
        Registered(Profile, "shell", &Shell)
    }

    // Pass a script file to cmd so the process launcher never has to quote
    // shell syntax. The commands run in the worker's own per-job directory.
    fn Script(Profile: &Path, Posix: &str, Windows: &str) -> Vec<String> {
        if cfg!(windows) {
            let File = Profile.join("fixture.cmd");
            std::fs::write(&File, format!("@echo off\r\n{Windows}\r\n")).unwrap();
            vec![
                "/d".into(),
                "/c".into(),
                File.to_string_lossy().into_owned(),
            ]
        } else {
            vec!["-c".into(), Posix.into()]
        }
    }

    fn RemoteCall(Job: &str, Kind: &str, Arguments: serde_json::Value) -> DeviceCall {
        serde_json::from_value(serde_json::json!({
            "Id": Job, "Kind": Kind,
            "Call": {"Id": format!("{Job}-call"), "Name": Remote::Kind, "Arguments": Arguments}
        }))
        .unwrap()
    }
    /// The approved preview of a shell command, and the call that runs it.
    async fn Approved(Worker: &Worker, Job: &str, Arguments: serde_json::Value) -> DeviceCall {
        let Prepared = Worker
            .Perform(
                RemoteCall(Job, "Prepare", Arguments.clone()),
                Arc::new(Notify::new()),
            )
            .await;
        let mut Run = RemoteCall(Job, "Run", Arguments);
        Run.Preview = Some(Prepared.Preview.expect("remote preview"));
        Run
    }
    fn Code(Reply: &DeviceReply) -> &str {
        &Reply.Fault.as_ref().expect("fault").Code
    }
    fn Content(Reply: &DeviceReply) -> &serde_json::Value {
        &Reply.Result.as_ref().expect("result").Content
    }

    #[tokio::test]
    async fn CapabilitiesReportTheRegisteredProgramsAndShellAccess() {
        let Profile = tempfile::tempdir().unwrap();
        let Empty = Capabilities(Profile.path().to_owned()).await.unwrap();
        assert!(Empty.Programs.is_empty());
        assert_eq!(Empty.ShellAccess, Some(false));
        let Digest = crate::DeviceCapabilities::ReportDigest(&Empty);
        assert_eq!(
            crate::DeviceCapabilities::ReportDigest(
                &Capabilities(Profile.path().to_owned()).await.unwrap()
            ),
            Digest
        );
        let Script = Profile.path().join("infer");
        std::fs::write(&Script, "#!/bin/sh\necho one\n").unwrap();
        let Program = Registered(Profile.path(), "infer", &Script);
        let Listed = Capabilities(Profile.path().to_owned()).await.unwrap();
        assert_eq!(Listed.Programs, vec![Program]);
        let WithProgram = crate::DeviceCapabilities::ReportDigest(&Listed);
        assert_ne!(WithProgram, Digest);
        // The file changes and its operator registers it again.
        std::fs::write(&Script, "#!/bin/sh\necho two\n").unwrap();
        Registered(Profile.path(), "infer", &Script);
        let Rehashed = crate::DeviceCapabilities::ReportDigest(
            &Capabilities(Profile.path().to_owned()).await.unwrap(),
        );
        assert_ne!(Rehashed, WithProgram);
        WithProfile(Profile.path(), |Record| {
            Record.ShellAccess = true;
            ((), true)
        })
        .unwrap();
        let Opened = Capabilities(Profile.path().to_owned()).await.unwrap();
        assert_eq!(Opened.ShellAccess, Some(true));
        assert_ne!(crate::DeviceCapabilities::ReportDigest(&Opened), Rehashed);
    }

    #[tokio::test]
    async fn RemoteCommandPreviewNamesTheRegisteredProgram() {
        let Profile = tempfile::tempdir().unwrap();
        let Program = RegisterShell(Profile.path());
        let Worker = Fixture(Profile.path());
        let Prepared = Worker
            .Perform(
                RemoteCall(
                    "preview",
                    "Prepare",
                    serde_json::json!({"Program": "shell", "Arguments": ["-c", "true"]}),
                ),
                Arc::new(Notify::new()),
            )
            .await;
        let Some(ArmillaryProtocol::ToolPreview::Command(Preview)) = Prepared.Preview else {
            panic!("command preview: {Prepared:?}");
        };
        assert_eq!(Preview.Command.ProgramId, "shell");
        assert_eq!(Preview.Command.Program, Program.Path);
        assert_eq!(Preview.Command.ProgramSha256, Program.Sha256);
        assert_eq!(Preview.Command.Arguments, ["-c", "true"]);
        assert_eq!(Preview.Command.Cwd, ".");
        assert_eq!(Preview.Command.TimeoutSeconds, 3600);
        assert_eq!(Preview.Command.OutputLimitBytes, 65_536);
        assert_eq!(Preview.Command.Isolation, "None");
        let Unknown = Worker
            .Perform(
                RemoteCall(
                    "unknown",
                    "Prepare",
                    serde_json::json!({"Program": "absent", "Arguments": []}),
                ),
                Arc::new(Notify::new()),
            )
            .await;
        assert_eq!(Code(&Unknown), "Execution.NotFound");
        let Unapproved = Worker
            .Perform(
                RemoteCall(
                    "unapproved",
                    "Run",
                    serde_json::json!({"Program": "shell", "Arguments": ["-c", "true"]}),
                ),
                Arc::new(Notify::new()),
            )
            .await;
        assert_eq!(Code(&Unapproved), "Tool.PreviewRequired");
    }

    #[tokio::test]
    async fn RemoteCommandRefusesAProgramThatChangedSinceItsRegistration() {
        let Profile = tempfile::tempdir().unwrap();
        let Script = Profile.path().join("infer");
        std::fs::write(&Script, "#!/bin/sh\necho one\n").unwrap();
        Registered(Profile.path(), "infer", &Script);
        let Worker = Fixture(Profile.path());
        let Arguments = serde_json::json!({"Program": "infer", "Arguments": []});
        let Run = Approved(&Worker, "changed", Arguments.clone()).await;
        std::fs::write(&Script, "#!/bin/sh\necho two\n").unwrap();
        let Prepared = Worker
            .Perform(
                RemoteCall("changed-again", "Prepare", Arguments),
                Arc::new(Notify::new()),
            )
            .await;
        assert_eq!(Code(&Prepared), "Execution.Changed");
        let Refused = Worker.Perform(Run, Arc::new(Notify::new())).await;
        assert_eq!(Code(&Refused), "Execution.Changed");
    }

    #[tokio::test]
    async fn RemoteCommandStartsOncePerJob() {
        let Profile = tempfile::tempdir().unwrap();
        RegisterShell(Profile.path());
        let Run = Approved(
            &Fixture(Profile.path()),
            "once",
            serde_json::json!({"Program": "shell", "Arguments": Script(Profile.path(), "echo started >> runs.txt; echo done", "echo started>>runs.txt\r\necho done")}),
        )
        .await;
        let First = Fixture(Profile.path())
            .Perform(Run.clone(), Arc::new(Notify::new()))
            .await;
        assert_eq!(Content(&First)["ExitCode"], 0, "{First:?}");
        assert_eq!(
            Content(&First)["Stdout"]
                .as_str()
                .unwrap()
                .replace("\r\n", "\n"),
            "done\n"
        );
        // The same Job again, from this connection and from a new one.
        let Worker = Fixture(Profile.path());
        assert_eq!(
            Worker.Perform(Run.clone(), Arc::new(Notify::new())).await,
            First
        );
        assert_eq!(
            Fixture(Profile.path())
                .Perform(Run, Arc::new(Notify::new()))
                .await,
            First
        );
        let Runs = Profile.path().join("jobs").join("once").join("runs.txt");
        assert_eq!(
            std::fs::read_to_string(Runs).unwrap().replace("\r\n", "\n"),
            "started\n"
        );
    }

    #[tokio::test]
    async fn RemoteCommandStopsAtItsDeadline() {
        let Profile = tempfile::tempdir().unwrap();
        RegisterShell(Profile.path());
        let Worker = Fixture(Profile.path());
        let Run = Approved(
            &Worker,
            "deadline",
            serde_json::json!({"Program": "shell", "Arguments": Script(Profile.path(), "echo begun; sleep 30", "echo begun\r\n:wait\r\ngoto wait"), "TimeoutSeconds": 1}),
        )
        .await;
        let Started = std::time::Instant::now();
        let Reply = Worker.Perform(Run, Arc::new(Notify::new())).await;
        assert!(Started.elapsed() < Duration::from_secs(10));
        assert_eq!(
            Content(&Reply)["Error"]["Code"],
            "Exec.Timeout",
            "{Reply:?}"
        );
        assert_eq!(
            Content(&Reply)["Stdout"]
                .as_str()
                .unwrap()
                .replace("\r\n", "\n"),
            "begun\n"
        );
        assert!(Reply.Result.as_ref().unwrap().IsError);
    }

    #[tokio::test]
    async fn RemoteCommandKeepsOutputUpToItsLimit() {
        let Profile = tempfile::tempdir().unwrap();
        RegisterShell(Profile.path());
        let Worker = Fixture(Profile.path());
        let Run = Approved(
            &Worker,
            "output",
            serde_json::json!({"Program": "shell", "Arguments": Script(Profile.path(), "head -c 200000 /dev/zero | tr '\\0' x; echo short >&2", "for /L %%i in (1,1,3000) do echo xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\r\n1>&2 echo short")}),
        )
        .await;
        let Reply = Worker.Perform(Run, Arc::new(Notify::new())).await;
        let Content = Content(&Reply);
        assert_eq!(Content["ExitCode"], 0, "{Reply:?}");
        assert_eq!(Content["Stdout"].as_str().unwrap().len(), 65_536);
        assert_eq!(Content["StdoutTruncated"], true);
        assert_eq!(
            Content["Stderr"].as_str().unwrap().replace("\r\n", "\n"),
            "short\n"
        );
        assert_eq!(Content["StderrTruncated"], false);
    }

    #[tokio::test]
    async fn RemoteCommandEndsWhenCancelled() {
        let Profile = tempfile::tempdir().unwrap();
        RegisterShell(Profile.path());
        let Worker = Fixture(Profile.path());
        let Run = Approved(
            &Worker,
            "cancelled",
            serde_json::json!({"Program": "shell", "Arguments": Script(Profile.path(), "sleep 30", ":wait\r\ngoto wait")}),
        )
        .await;
        let Cancel = Arc::new(Notify::new());
        let Cancelling = Cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            Cancelling.notify_one();
        });
        let Started = std::time::Instant::now();
        let Reply = Worker.Perform(Run.clone(), Cancel).await;
        assert!(Started.elapsed() < Duration::from_secs(10));
        assert_eq!(
            Content(&Reply)["Error"]["Code"],
            "Run.Cancelled",
            "{Reply:?}"
        );
        // The cancelled Job is answered with its outcome, not run again.
        assert_eq!(Worker.Perform(Run, Arc::new(Notify::new())).await, Reply);
    }
}
