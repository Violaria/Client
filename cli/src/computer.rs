//! This computer as the place Sessions work in: the folders its operator
//! allowed, and the connection that runs the calls of a Host in them.
use crate::{
    app::state::{configHome, stateHome},
    registry::{Operation, PathValue::Identifier},
    transport::{Client, Failure, FrameDecoder, Result},
};
use armillaryProject::folder::{self, Entry, Folder, Ledger};
use armillaryProtocol::{
    ComputerCall, ComputerCallKind, ComputerConnect, ComputerList, ComputerPlatform, ComputerReply,
    LIMIT_EVENT_IDLE_MILLISECONDS, validate,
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
#[serde(rename_all = "camelCase")]
struct Record {
    id: String,
    /// The folders in which Sessions may read, write and run commands.
    #[serde(default)]
    folders: Vec<String>,
}
fn recordPath() -> Result<PathBuf> {
    Ok(stateHome()?.join("computer.json"))
}
fn record() -> Result<Record> {
    let path = recordPath()?;
    match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(fault),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let record = Record {
                id: uuid::Uuid::new_v4().to_string(),
                folders: Vec::new(),
            };
            save(&record)?;
            Ok(record)
        }
        Err(error) => Err(fault(error)),
    }
}
fn save(record: &Record) -> Result<()> {
    let path = recordPath()?;
    std::fs::create_dir_all(path.parent().expect("A file has a directory")).map_err(fault)?;
    crate::durable::replace(&path, &serde_json::to_vec_pretty(record).map_err(fault)?)
        .map_err(fault)
}
pub(crate) fn identity() -> Result<String> {
    Ok(record()?.id)
}
/// Whether Sessions may work in a folder.
pub(crate) fn allowed(path: &str) -> Result<bool> {
    Ok(record()?.folders.iter().any(|folder| folder == path))
}
pub(crate) fn allow(path: &str) -> Result<()> {
    let mut record = record()?;
    record.folders.push(path.into());
    save(&record)
}
/// The path of the directory this process was started in, unless that is the
/// home directory or the root of a file system.
pub(crate) fn here() -> Result<Option<String>> {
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
pub(crate) async fn open(client: &Client, path: &str) -> Result<armillaryProtocol::Folder> {
    let id = identity()?;
    announce(client, &id).await?;
    let value = client
        .json(
            &Operation::OpenFolder.endpoint(&[("computerId", Identifier(&id))])?,
            Some(json!({ "path": path })),
            None,
            None,
        )
        .await?;
    validate("Folder", &value).map_err(|error| Failure::new("protocol.invalid", error))?;
    crate::wire::decode(&value)
}
pub(crate) async fn list(client: &Client) -> Result<ComputerList> {
    let value = client
        .json(&Operation::ListComputers.endpoint(&[])?, None, None, None)
        .await?;
    validate("ComputerList", &value).map_err(|error| Failure::new("protocol.invalid", error))?;
    crate::wire::decode(&value)
}
pub(crate) async fn forget(client: &Client, id: &str) -> Result<()> {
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
pub(crate) struct Connection {
    /// Whether this computer is connected, by this process or another.
    pub online: watch::Receiver<bool>,
    task: JoinHandle<()>,
}
impl Drop for Connection {
    fn drop(&mut self) {
        self.task.abort();
    }
}
pub(crate) fn connect(client: Client, server: &str) -> Result<Connection> {
    let id = identity()?;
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
            let connected = list(&worker.client).await.is_ok_and(|list| {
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
        let idle = Duration::from_millis(LIMIT_EVENT_IDLE_MILLISECONDS);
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
                        validate("ComputerCall", &frame.data)
                            .map_err(|error| Failure::new("protocol.invalid", error))?;
                        self.receive(crate::wire::decode(&frame.data)?);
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
        let refuse = |code: &str, message: String| folder::reply(Err(folder::fault(code, message)));
        let Some(path) = request.path else {
            return refuse("request.invalid", "The call names no folder".into());
        };
        match allowed(&path) {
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
            let described =
                tokio::task::spawn_blocking(move || folder::context(Path::new(&path), &config));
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
                Ok(Err(fault)) => folder::reply(Err(fault)),
                Err(error) => refuse("tool.join", error.to_string()),
            };
        }
        if call.name == "EditorDiagnostics" {
            let outcome = crate::app::diagnostics(Path::new(&path), &call.arguments).await;
            return folder::reply(
                outcome
                    .map(|content| folder::answer(&call, content))
                    .map_err(|error| folder::fault("editor.unavailable", error.details)),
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
            // The Host learns the outcome now; only a retry of this call would not.
            eprintln!("{error}");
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
