//! This computer as the place Sessions work in: the folders its operator
//! allowed, and the connection that runs the calls of a Host in them.
use crate::{
    Profile::{ConfigHome as configHome, StateHome as stateHome},
    Registry::{Operation, PathValue::Identifier},
    Transport::{Client, Failure, FrameDecoder, Result},
};
use ArmillaryProject::FolderWorkspace::{self, Entry, Folder, Ledger};
use ArmillaryProtocol::{
    ComputerCall, ComputerCallKind, ComputerConnect, ComputerList, ComputerPlatform, ComputerReply,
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
const BEAT: Duration = Duration::from_secs(30);
/// Between two attempts to connect, or to look whether another process is connected.
const RETRY: Duration = Duration::from_secs(3);
/// How long an answer is offered to a Host that cannot be reached.
const ANSWER: Duration = Duration::from_secs(300);

fn fault(error: impl std::fmt::Display) -> Failure {
    Failure::new("file.state", error.to_string())
}

/// What this computer keeps about itself.
#[derive(Serialize, Deserialize)]
struct ComputerProfile {
    #[serde(alias = "id")]
    Id: String,
    /// The folders in which Sessions may read, write and run commands.
    #[serde(default, alias = "folders")]
    Folders: Vec<String>,
}
/// Serialize first registration and allowlist updates across CLI and desktop processes.
fn WithProfile<T>(
    state: &Path,
    operation: impl FnOnce(&mut ComputerProfile) -> (T, bool),
) -> Result<T> {
    std::fs::create_dir_all(state).map_err(fault)?;
    let guard = std::fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(state.join("ComputerProfile.lock"))
        .map_err(fault)?;
    guard.lock().map_err(fault)?;
    let path = state.join("computer.json");
    let (mut record, created) = match std::fs::read(&path) {
        Ok(bytes) => (serde_json::from_slice(&bytes).map_err(fault)?, false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (
            ComputerProfile {
                Id: uuid::Uuid::new_v4().to_string(),
                Folders: Vec::new(),
            },
            true,
        ),
        Err(error) => return Err(fault(error)),
    };
    let (result, changed) = operation(&mut record);
    if created || changed {
        crate::Durable::ReplaceFile(&path, &serde_json::to_vec_pretty(&record).map_err(fault)?)
            .map_err(fault)?;
    }
    Ok(result)
}
pub fn Identity() -> Result<String> {
    WithProfile(&stateHome()?, |record| (record.Id.clone(), false))
}
pub fn IsAllowed(path: &str) -> Result<bool> {
    AllowedInProfile(&stateHome()?, path)
}
fn AllowedInProfile(State: &Path, path: &str) -> Result<bool> {
    WithProfile(State, |record| {
        (record.Folders.iter().any(|folder| folder == path), false)
    })
}
pub fn Allow(path: &str) -> Result<()> {
    WithProfile(&stateHome()?, |record| {
        let changed = !record.Folders.iter().any(|folder| folder == path);
        if changed {
            record.Folders.push(path.into());
        }
        ((), changed)
    })
}
/// The path of the directory this process was started in, unless that is the
/// home directory or the root of a file system.
pub fn CurrentFolder() -> Result<Option<String>> {
    let current = std::env::current_dir().map_err(fault)?;
    let path = Folder::open(&current).map_err(fault)?.path();
    let home = ["HOME", "USERPROFILE"].into_iter().any(|name| {
        std::env::var_os(name)
            .and_then(|home| Folder::open(Path::new(&home)).ok())
            .is_some_and(|home| home.path() == path)
    });
    let root = Path::new(&path).parent().is_none();
    Ok((!home && !root).then_some(path))
}
fn name() -> String {
    let named = if cfg!(windows) {
        std::env::var("COMPUTERNAME").ok()
    } else {
        std::fs::read_to_string("/etc/hostname")
            .ok()
            .or_else(|| std::env::var("HOSTNAME").ok())
    };
    named
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "computer".into())
}
const PLATFORM: ComputerPlatform = if cfg!(windows) {
    ComputerPlatform::Windows
} else if cfg!(target_os = "macos") {
    ComputerPlatform::Macos
} else {
    ComputerPlatform::Linux
};

/// Tells the Host of this computer.
async fn announce(client: &Client, id: &str) -> Result<()> {
    let request = ComputerConnect {
        id: id.into(),
        name: name(),
        platform: PLATFORM,
    };
    client
        .json(
            &Operation::ConnectComputer.endpoint(&[])?,
            Some(json!(request)),
            None,
            None,
        )
        .await?;
    Ok(())
}
/// The folder at `path` as the Host knows it.
pub async fn OpenFolder(client: &Client, path: &str) -> Result<ArmillaryProtocol::Folder> {
    let id = Identity()?;
    announce(client, &id).await?;
    let value = client
        .json(
            &Operation::OpenFolder.endpoint(&[("computerId", Identifier(&id))])?,
            Some(json!({ "path": path })),
            None,
            None,
        )
        .await?;
    ValidateDocument("Folder", &value).map_err(|error| Failure::new("protocol.invalid", error))?;
    crate::Wire::decode(&value)
}
pub async fn ListComputers(client: &Client) -> Result<ComputerList> {
    let value = client
        .json(&Operation::ListComputers.endpoint(&[])?, None, None, None)
        .await?;
    ValidateDocument("ComputerList", &value)
        .map_err(|error| Failure::new("protocol.invalid", error))?;
    crate::Wire::decode(&value)
}
pub async fn Forget(client: &Client, id: &str) -> Result<()> {
    client
        .json(
            &Operation::DeleteComputer.endpoint(&[("computerId", Identifier(id))])?,
            None,
            None,
            None,
        )
        .await?;
    Ok(())
}

/// The connection of this computer, kept until this is dropped.
pub struct Connection {
    /// Whether this computer is connected, by this process or another.
    pub online: watch::Receiver<bool>,
    task: JoinHandle<()>,
}
impl Drop for Connection {
    fn drop(&mut self) {
        self.task.abort();
    }
}
pub fn Connect(client: Client, server: &str) -> Result<Connection> {
    let id = Identity()?;
    let state = stateHome()?;
    let config = configHome()?;
    let lock = state.join(format!(
        "computer-{:.16}.lock",
        format!("{:x}", sha2::Sha256::digest(server.as_bytes()))
    ));
    let ledger = Arc::new(Ledger::open(&state).map_err(fault)?);
    let (told, online) = watch::channel(false);
    let task = tokio::spawn(async move {
        let worker = Arc::new(Worker {
            client,
            id,
            ledger,
            config,
            state,
            running: Mutex::default(),
        });
        loop {
            if let Some(_lease) = lease(&lock) {
                // This process connects from here on.
                loop {
                    // A connection that ended is made again.
                    let _ = worker.serve(&told).await;
                    told.send_replace(false);
                    tokio::time::sleep(RETRY).await;
                }
            }
            // Another process of this computer holds the connection.
            let connected = ListComputers(&worker.client).await.is_ok_and(|list| {
                list.items
                    .iter()
                    .any(|computer| computer.id == worker.id && computer.online)
            });
            told.send_replace(connected);
            tokio::time::sleep(RETRY).await;
        }
    });
    Ok(Connection { online, task })
}
/// The right of one process to connect this computer.
fn lease(path: &Path) -> Option<std::fs::File> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .ok()?;
    file.try_lock().ok()?;
    Some(file)
}

struct Worker {
    client: Client,
    id: String,
    ledger: Arc<Ledger>,
    /// Where the operator's own skills are.
    config: PathBuf,
    /// Where what file changes replaced is kept.
    state: PathBuf,
    /// The calls that are running, by ID.
    running: Mutex<HashMap<String, Arc<Notify>>>,
}
impl Worker {
    fn running(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Notify>>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Holds one stream of calls until it ends.
    async fn serve(self: &Arc<Self>, online: &watch::Sender<bool>) -> Result<()> {
        announce(&self.client, &self.id).await?;
        let mut stream = self.client.computerCalls(&self.id).await?;
        online.send_replace(true);
        let idle = Duration::from_millis(LimitEventIdleMilliseconds);
        let mut decoder = FrameDecoder::default();
        let mut beat = tokio::time::interval_at(tokio::time::Instant::now() + BEAT, BEAT);
        loop {
            tokio::select! {
                chunk = tokio::time::timeout(idle, stream.chunk()) => {
                    let chunk = chunk
                        .map_err(|_| Failure::new("connection.idle", "The stream is silent"))?
                        .map_err(|error| Failure::new("connection.stream", error.to_string()))?;
                    let Some(chunk) = chunk else {
                        return Ok(());
                    };
                    for frame in decoder.push(&chunk)? {
                        ValidateDocument("ComputerCall", &frame.data)
                            .map_err(|error| Failure::new("protocol.invalid", error))?;
                        self.receive(crate::Wire::decode(&frame.data)?);
                    }
                }
                _ = beat.tick() => {
                    let worker = self.clone();
                    tokio::spawn(async move {
                        // A Host that did not hear this ends the stream.
                        let _ = announce(&worker.client, &worker.id).await;
                    });
                }
            }
        }
    }
    fn receive(self: &Arc<Self>, call: ComputerCall) {
        let mut running = self.running();
        if call.kind == ComputerCallKind::Cancel {
            if let Some(cancel) = running.get(&call.id) {
                cancel.notify_one();
            }
            return;
        }
        // A call that is sent again while it runs is answered once.
        if running.contains_key(&call.id) {
            return;
        }
        let cancel = Arc::new(Notify::new());
        running.insert(call.id.clone(), cancel.clone());
        drop(running);
        let worker = self.clone();
        tokio::spawn(async move {
            let id = call.id.clone();
            let reply = worker.perform(call, cancel).await;
            worker.answer(&id, &reply).await;
            worker.running().remove(&id);
        });
    }
    async fn perform(&self, request: ComputerCall, cancel: Arc<Notify>) -> ComputerReply {
        let refuse = |code: &str, message: String| {
            FolderWorkspace::reply(Err(FolderWorkspace::fault(code, message)))
        };
        let Some(path) = request.path else {
            return refuse("request.invalid", "The call names no folder".into());
        };
        match AllowedInProfile(&self.state, &path) {
            Ok(true) => {}
            Ok(false) => {
                return refuse(
                    "workspace.folder",
                    format!("The operator of this computer has not allowed Sessions in {path}"),
                );
            }
            Err(error) => return refuse(&error.code, error.details),
        }
        if request.kind == ComputerCallKind::Describe {
            let config = self.config.clone();
            let described = tokio::task::spawn_blocking(move || {
                FolderWorkspace::context(Path::new(&path), &config)
            });
            return match described.await {
                Ok(Ok(context)) => ComputerReply {
                    context: Some(context),
                    preview: None,
                    result: None,
                    fault: None,
                },
                Ok(Err(error)) => refuse("workspace.missing", error.to_string()),
                Err(error) => refuse("tool.join", error.to_string()),
            };
        }
        let Some(call) = request.call else {
            return refuse("request.invalid", "The call names no tool".into());
        };
        let folder = match Folder::open(Path::new(&path)) {
            Ok(folder) => Arc::new(folder.keeping(&self.state)),
            Err(error) => return refuse("workspace.missing", error.to_string()),
        };
        if request.kind == ComputerCallKind::Prepare {
            return match tokio::task::spawn_blocking(move || folder.prepare(&call)).await {
                Ok(Ok(preview)) => ComputerReply {
                    context: None,
                    preview: Some(preview),
                    result: None,
                    fault: None,
                },
                Ok(Err(fault)) => FolderWorkspace::reply(Err(fault)),
                Err(error) => refuse("tool.join", error.to_string()),
            };
        }
        if call.name == "EditorDiagnostics" {
            let outcome = crate::EditorBridge::diagnostics(Path::new(&path), &call.arguments).await;
            return FolderWorkspace::reply(
                outcome
                    .map(|content| FolderWorkspace::answer(&call, content))
                    .map_err(|error| FolderWorkspace::fault("editor.unavailable", error.details)),
            );
        }
        let changes = request.preview.is_some();
        if changes {
            match self.ledger.begin(&request.id) {
                Ok(Entry::Begun) => {}
                Ok(Entry::Known(reply)) => return *reply,
                Err(error) => return refuse("file.state", error.to_string()),
            }
        }
        let reply = folder
            .invoke(
                call,
                request.preview,
                async move { cancel.notified().await },
            )
            .await;
        if changes && let Err(error) = self.ledger.finish(&request.id, &reply) {
            let mut Fault = FolderWorkspace::fault("tool.effectUnknown", error.to_string());
            Fault.unknown = Some(true);
            return FolderWorkspace::reply(Err(Fault));
        }
        reply
    }
    async fn answer(&self, id: &str, reply: &ComputerReply) {
        let send = async {
            loop {
                let endpoint = Operation::ReplyComputerCall.endpoint(&[
                    ("computerId", Identifier(&self.id)),
                    ("callId", Identifier(id)),
                ]);
                let Ok(endpoint) = endpoint else { return };
                match self
                    .client
                    .json(&endpoint, Some(json!(reply)), None, None)
                    .await
                {
                    Err(error) if error.disconnected() => tokio::time::sleep(RETRY).await,
                    // Delivered, or the Host no longer waits for it.
                    _ => return,
                }
            }
        };
        // A Host that comes back later asks again.
        let _ = tokio::time::timeout(ANSWER, send).await;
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
        }).unwrap();
        let OpenWorker = || Worker {
            client: Client::withKey("http://127.0.0.1:1", "fixture").unwrap(),
            id: "folder-test".into(),
            ledger: Arc::new(Ledger::open(Profile.path()).unwrap()),
            config: Profile.path().to_owned(),
            state: Profile.path().to_owned(),
            running: Mutex::default(),
        };
        let mut Request: ComputerCall = serde_json::from_value(serde_json::json!({
            "id": "accepted-write", "kind": "prepare", "path": PathName,
            "call": {"id": "tool-call", "name": "Write", "arguments": {
                "path": "accepted.txt", "expectedVersion": "missing", "content": "approved"
            }}
        })).unwrap();
        let Worker = OpenWorker();
        let Preview = Worker.perform(Request.clone(), Arc::new(Notify::new())).await;
        Request.preview = Some(Preview.preview.expect("file preview"));
        Request.kind = ComputerCallKind::Invoke;
        let First = Worker.perform(Request.clone(), Arc::new(Notify::new())).await;
        assert!(First.result.as_ref().is_some_and(|Result| !Result.isError), "{First:?}");
        drop(Worker);
        let FileName = Workspace.path().join("accepted.txt");
        assert_eq!(std::fs::read_to_string(&FileName).unwrap(), "approved");
        std::fs::write(&FileName, "later change").unwrap();
        assert_eq!(OpenWorker().perform(Request, Arc::new(Notify::new())).await, First);
        assert_eq!(std::fs::read_to_string(FileName).unwrap(), "later change");
    }

    #[test]
    fn ConcurrentClientsKeepTheSameIdentityAndAllAllowedFolders() {
        let State = tempfile::tempdir().unwrap();
        let PathName = State.path().join("computer.json");
        std::fs::write(&PathName, br#"{"id":"OldPc","folders":["Mixed/Folder"]}"#).unwrap();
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
