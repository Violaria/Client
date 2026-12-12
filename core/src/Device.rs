//! This device as the place Sessions work in: the folders its operator
//! allowed, and the connection that runs the calls of a Host in them.
use crate::{
    Profile::{ConfigHome, StateHome},
    Registry::{Operation, PathValue::Identifier},
    Transport::{Client, Failure, FrameDecoder, Result},
};
use ArmillaryProject::FolderWorkspace::{self, Entry, Folder, Ledger};
use ArmillaryProtocol::{
    DeviceCall, DeviceCallKind, DeviceConnect, DeviceList, DevicePlatform, DeviceReply,
    LimitEventIdleMilliseconds, ValidateDocument,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::Digest;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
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

fn Fault(Error: impl std::fmt::Display) -> Failure {
    Failure::New("File.State", Error.to_string())
}

/// What this device keeps about itself.
#[derive(Serialize, Deserialize)]
struct DeviceProfile {
    #[serde(alias = "id")]
    #[serde(rename = "Id")]
    Id: String,
    /// The folders in which Sessions may read, write and run commands.
    #[serde(default, alias = "folders")]
    #[serde(rename = "Folders")]
    Folders: Vec<String>,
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
                Folders: Vec::new(),
            },
            true,
        ),
        Err(Error) => return Err(Fault(Error)),
    };
    let (Result, Changed) = Operation(&mut Record);
    if Created || Changed {
        crate::Durable::ReplaceFile(&Path, &serde_json::to_vec_pretty(&Record).map_err(Fault)?)
            .map_err(Fault)?;
    }
    Ok(Result)
}
pub fn Identity() -> Result<String> {
    WithProfile(&StateHome()?, |Record| (Record.Id.clone(), false))
}
pub fn IsAllowed(Path: &str) -> Result<bool> {
    AllowedInProfile(&StateHome()?, Path)
}
fn AllowedInProfile(State: &Path, Path: &str) -> Result<bool> {
    WithProfile(State, |Record| {
        (Record.Folders.iter().any(|Folder| Folder == Path), false)
    })
}
pub fn Allow(Path: &str) -> Result<()> {
    WithProfile(&StateHome()?, |Record| {
        let Changed = !Record.Folders.iter().any(|Folder| Folder == Path);
        if Changed {
            Record.Folders.push(Path.into());
        }
        ((), Changed)
    })
}
/// The path of the directory this process was started in, unless that is the
/// home directory, the root of a file system or inside the Windows directory.
pub fn CurrentFolder() -> Result<Option<String>> {
    let Current = std::env::current_dir().map_err(Fault)?;
    let Path = Folder::Open(&Current).map_err(Fault)?.Path();
    let Home = ["HOME", "USERPROFILE"].into_iter().any(|Name| {
        std::env::var_os(Name)
            .and_then(|Home| Folder::Open(Path::new(&Home)).ok())
            .is_some_and(|Home| Home.Path() == Path)
    });
    let Root = Path::new(&Path).parent().is_none();
    let System = cfg!(windows)
        && std::env::var_os("SystemRoot")
            .and_then(|System| Folder::Open(Path::new(&System)).ok())
            .is_some_and(|System| Path::new(&Path).starts_with(System.Path()));
    Ok((!Home && !Root && !System).then_some(Path))
}
fn Name() -> String {
    let Named = if cfg!(windows) {
        std::env::var("DEVICENAME").ok()
    } else {
        std::fs::read_to_string("/etc/hostname")
            .ok()
            .or_else(|| std::env::var("HOSTNAME").ok())
    };
    Named
        .map(|Name| Name.trim().to_owned())
        .filter(|Name| !Name.is_empty())
        .unwrap_or_else(|| "Device".into())
}
const Platform: DevicePlatform = if cfg!(windows) {
    DevicePlatform::Windows
} else if cfg!(target_os = "macos") {
    DevicePlatform::Macos
} else {
    DevicePlatform::Linux
};

/// Tells the Host of this device.
async fn Announce(Client: &Client, Id: &str) -> Result<()> {
    let Request = DeviceConnect {
        Id: Id.into(),
        Name: Name(),
        Platform: Platform,
    };
    Client
        .Json(
            &Operation::ConnectDevice.Endpoint(&[])?,
            Some(json!(Request)),
            None,
            None,
        )
        .await?;
    Ok(())
}
/// The folder at `path` as the Host knows it.
pub async fn OpenFolder(Client: &Client, Path: &str) -> Result<ArmillaryProtocol::Folder> {
    let Id = Identity()?;
    Announce(Client, &Id).await?;
    let Value = Client
        .Json(
            &Operation::OpenFolder.Endpoint(&[("DeviceId", Identifier(&Id))])?,
            Some(json!({ "Path": Path })),
            None,
            None,
        )
        .await?;
    ValidateDocument("Folder", &Value).map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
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
/// Whether the Host keeps the folder at `path` of this device; it forgets
/// the folders its operator deletes, which are then allowed again.
pub async fn HostKeeps(Client: &Client, Path: &str) -> Result<bool> {
    let Id = Identity()?;
    Ok(ListDevices(Client)
        .await?
        .Items
        .iter()
        .filter(|Device| Device.Id == Id)
        .flat_map(|Device| &Device.Folders)
        .any(|Folder| Folder.Path == Path))
}
/// Gives this device another name on the Host.
pub async fn Rename(Client: &Client, Name: &str) -> Result<ArmillaryProtocol::DeviceView> {
    let Id = Identity()?;
    Announce(Client, &Id).await?;
    let Value = Client
        .Json(
            &Operation::RenameDevice.Endpoint(&[("DeviceId", Identifier(&Id))])?,
            Some(json!({ "Name": Name })),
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
    /// Takes the right, unless another process has it.
    pub fn Take(Server: &str) -> Result<Option<Self>> {
        let State = StateHome()?;
        std::fs::create_dir_all(&State).map_err(Fault)?;
        Ok(Lease(&LockPath(&State, Server, "background")).map(|_Lease| Self { _Lease }))
    }
}
/// Connects this device. With a background process starting, that one is given the time to connect it first.
pub fn Connect(Client: Client, Server: &str, AfterBackground: bool) -> Result<Connection> {
    let Id = Identity()?;
    let State = StateHome()?;
    let Config = ConfigHome()?;
    let Lock = LockPath(&State, Server, "lock");
    let Ledger = Arc::new(Ledger::Open(&State).map_err(Fault)?);
    let (Told, Online) = watch::channel(false);
    let Worker = Arc::new(Worker {
        Client,
        Id,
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
            if !Waiting && let Some(_Lease) = Lease(&Lock) {
                // This process connects from here on.
                loop {
                    // A connection that ended is made again.
                    let _ = Worker.Serve(&Told).await;
                    Told.send_replace(false);
                    tokio::time::sleep(Retry).await;
                }
            }
            // Another process of this device holds the connection.
            let Connected = ListDevices(&Worker.Client).await.is_ok_and(|List| {
                List.Items
                    .iter()
                    .any(|Device| Device.Id == Worker.Id && Device.Online)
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
    Client: Client,
    Id: String,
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
        self.Running.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Holds one stream of calls until it ends.
    async fn Serve(self: &Arc<Self>, Online: &watch::Sender<bool>) -> Result<()> {
        Announce(&self.Client, &self.Id).await?;
        let mut Stream = self.Client.DeviceCalls(&self.Id).await?;
        Online.send_replace(true);
        let Idle = Duration::from_millis(LimitEventIdleMilliseconds);
        let mut Decoder = FrameDecoder::default();
        let mut Beat =
            tokio::time::interval_at(tokio::time::Instant::now() + BeatInterval, BeatInterval);
        loop {
            tokio::select! {
                Chunk = tokio::time::timeout(Idle, Stream.chunk()) => {
                    let Chunk = Chunk
                        .map_err(|_| Failure::New("Connection.Idle", "The stream is silent"))?
                        .map_err(|Error| Failure::New("Connection.Stream", Error.to_string()))?;
                    let Some(Chunk) = Chunk else {
                        return Ok(());
                    };
                    for Frame in Decoder.Push(&Chunk)? {
                        ValidateDocument("DeviceCall", &Frame.Data)
                            .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                        self.Receive(crate::Wire::Decode(&Frame.Data)?);
                    }
                }
                _ = Beat.tick() => {
                    let Worker = self.clone();
                    tokio::spawn(async move {
                        // A Host that did not hear this ends the stream.
                        let _ = Announce(&Worker.Client, &Worker.Id).await;
                    });
                }
            }
        }
    }
    fn Receive(self: &Arc<Self>, Call: DeviceCall) {
        let mut Running = self.Running();
        if Call.Kind == DeviceCallKind::Cancel {
            if let Some(Cancel) = Running.get(&Call.Id) {
                Cancel.notify_one();
            }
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
            let Reply = Worker.Perform(Call, Cancel).await;
            Worker.Answer(&Id, &Reply).await;
            Worker.Running().remove(&Id);
        });
    }
    async fn Perform(&self, Request: DeviceCall, Cancel: Arc<Notify>) -> DeviceReply {
        let Refuse = |Code: &str, Message: String| {
            FolderWorkspace::Reply(Err(FolderWorkspace::Fault(Code, Message)))
        };
        let Some(Path) = Request.Path else {
            return Refuse("Request.Invalid", "The call names no folder".into());
        };
        match AllowedInProfile(&self.State, &Path) {
            Ok(true) => {}
            Ok(false) => {
                return Refuse(
                    "Workspace.Folder",
                    format!("The operator of this device has not allowed Sessions in {Path}"),
                );
            }
            Err(Error) => return Refuse(&Error.Code, Error.Details),
        }
        if Request.Kind == DeviceCallKind::Describe {
            let Config = self.Config.clone();
            let Described = tokio::task::spawn_blocking(move || {
                FolderWorkspace::Context(Path::new(&Path), &Config)
            });
            return match Described.await {
                Ok(Ok(Context)) => DeviceReply {
                    Context: Some(Context),
                    Preview: None,
                    Result: None,
                    Fault: None,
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
        let Changes = Request.Preview.is_some();
        if Changes {
            match self.Ledger.Begin(&Request.Id) {
                Ok(Entry::Begun) => {}
                Ok(Entry::Known(Reply)) => return *Reply,
                Err(Error) => return Refuse("File.State", Error.to_string()),
            }
        }
        let Reply = Folder
            .Invoke(
                Call,
                Request.Preview,
                async move { Cancel.notified().await },
            )
            .await;
        if Changes && let Err(Error) = self.Ledger.Finish(&Request.Id, &Reply) {
            let mut Fault = FolderWorkspace::Fault("Tool.EffectUnknown", Error.to_string());
            Fault.Unknown = Some(true);
            return FolderWorkspace::Reply(Err(Fault));
        }
        Reply
    }
    async fn Answer(&self, Id: &str, Reply: &DeviceReply) {
        let Send = async {
            loop {
                let Endpoint = Operation::ReplyDeviceCall.Endpoint(&[
                    ("DeviceId", Identifier(&self.Id)),
                    ("CallId", Identifier(Id)),
                ]);
                let Ok(Endpoint) = Endpoint else { return };
                match self
                    .Client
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
        let _ = tokio::time::timeout(Answer, Send).await;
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
            Record.Folders.push(PathName.to_owned());
            ((), true)
        })
        .unwrap();
        let OpenWorker = || Worker {
            Client: Client::WithKey("http://127.0.0.1:1", "Fixture").unwrap(),
            Id: "folder-test".into(),
            Ledger: Arc::new(Ledger::Open(Profile.path()).unwrap()),
            Config: Profile.path().to_owned(),
            State: Profile.path().to_owned(),
            Running: Mutex::default(),
        };
        let mut Request: DeviceCall = serde_json::from_value(serde_json::json!({
            "Id": "accepted-write", "Kind": "Prepare", "Path": PathName,
            "Call": {"Id": "tool-call", "Name": "Write", "Arguments": {
                "Path": "accepted.txt", "ExpectedVersion": "missing", "Content": "Approved"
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
        assert_eq!(
            OpenWorker().Perform(Request, Arc::new(Notify::new())).await,
            First
        );
        assert_eq!(std::fs::read_to_string(FileName).unwrap(), "later change");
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
                            Profile.Folders.push(format!("Folder{Number}"));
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
        assert_eq!(Saved["Folders"][0], "Mixed/Folder");
        assert_eq!(Saved["Folders"].as_array().unwrap().len(), 5);
        assert!(Saved.get("id").is_none());
        std::fs::write(&PathName, br#"{"Id":"a","id":"b","Folders":[]}"#).unwrap();
        assert!(WithProfile(State.path(), |_| ((), false)).is_err());
    }
}
