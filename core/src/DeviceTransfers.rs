//! This device as one end of a transfer: the source lists and sends its
//! files, the destination receives, checks and places them. Chunks go
//! directly when the destination reaches the source, over a connection the
//! Host bridges when it does not, and in chunks the Host stages otherwise.
use crate::Project::FolderWorkspace::{Answer, Fault as DeviceFaultOf};
use crate::{
    Registry::{
        Operation,
        PathValue::{Identifier, Number},
    },
    Transport::{Client, Failure},
};
use ArmillaryProtocol::{
    DeviceFault, ToolCall, ToolResult, TransferChunkReceipt, TransferChunkState, TransferFile,
    TransferManifest, TransferMode, TransferOffer, TransferProgress, TransferReplace,
    TransferReport, TransferSide, TransferState,
};
use ring::{
    aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey},
    hmac,
    rand::{SecureRandom, SystemRandom},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    io::{Read, Seek, SeekFrom, Write},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::{Component, Path, PathBuf},
    sync::Arc,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::watch,
    task::JoinSet,
};

/// The calls of a transfer.
pub const Kind: &str = "Transfer";
/// The size of every chunk but the last of a file.
const ChunkBytes: u64 = 8 << 20;
/// Between two looks at what the other end did.
const Poll: Duration = Duration::from_secs(1);
/// Before a chunk the Host has no room for is sent again.
const Full: Duration = Duration::from_secs(2);
/// How long the destination tries to reach the source directly.
const Reach: Duration = Duration::from_secs(10);
/// How long the source accepts direct connections.
const TicketLife: Duration = Duration::from_secs(600);
/// When the destination adds the bridge to its attempts.
const BridgeAfter: Duration = Duration::from_secs(3);
/// How long the destination waits at the bridge for the source.
const BridgeWait: Duration = Duration::from_secs(15);
/// Between two attempts of the source to wait at the bridge.
const BridgeRetry: Duration = Duration::from_secs(5);
/// The protocol a connection to the bridge is upgraded to.
const BridgeProtocol: &str = "armillary-bridge";

/// A connection that carries a direct transfer: to the source itself, or
/// through the Host.
trait Io: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + std::marker::Send {}
impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + std::marker::Send> Io for T {}
type Stream_ = Box<dyn Io>;
const ManifestFiles: usize = 100_000;

type Outcome<T> = std::result::Result<T, DeviceFault>;

fn Fault(Code: &str, Message: impl Into<String>) -> DeviceFault {
    DeviceFaultOf(Code, Message)
}
fn Io(Error: std::io::Error) -> DeviceFault {
    Fault("File.State", Error.to_string())
}
fn Wire(Error: Failure) -> DeviceFault {
    Fault(&Error.Code, Error.Details)
}

/// What the Host asks of this device.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
    Role: String,
    Path: String,
    #[serde(default)]
    Job: Option<String>,
    #[serde(default)]
    Name: Option<String>,
    #[serde(default)]
    Directory: Option<bool>,
    #[serde(default)]
    Replace: Option<TransferReplace>,
    #[serde(default)]
    Transfer: Option<String>,
    #[serde(default)]
    Manifest: Option<TransferManifest>,
    #[serde(default)]
    Direct: Option<Direct>,
}
/// The ticket that names a transfer to its source and the key, in hex,
/// that only its two devices learn.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Direct {
    Ticket: String,
    Key: String,
}

/// Where this device keeps a transfer's paths: its allowed folders and the
/// directories of its Jobs; and how other devices reach it directly.
pub struct Places {
    pub State: PathBuf,
    pub Folders: Vec<String>,
    /// The allowed folders mounted read-only, which receive nothing.
    pub ReadOnly: Vec<String>,
    /// The port it accepts direct transfers on; any when absent.
    pub Port: Option<u16>,
    /// Addresses with ports its operator registered, such as a forwarded port.
    pub Addresses: Vec<String>,
}

/// A path without `.` and `..`, or none when it leaves its root.
fn Normal(Path: &Path) -> Option<PathBuf> {
    let mut Normal = PathBuf::new();
    for Part in Path.components() {
        match Part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !Normal.pop() {
                    return None;
                }
            }
            Other => Normal.push(Other),
        }
    }
    Some(Normal)
}
/// `path` with the part that exists resolved, so a link cannot lead out of a folder.
fn Resolved(Path: &Path) -> PathBuf {
    let mut Rest = vec![];
    let mut Existing = Path.to_path_buf();
    while !Existing.exists() {
        match (Existing.file_name(), Existing.parent()) {
            (Some(Name), Some(Parent)) => {
                Rest.push(Name.to_owned());
                Existing = Parent.to_path_buf();
            }
            _ => return Path.to_path_buf(),
        }
    }
    let mut Real = std::fs::canonicalize(&Existing).unwrap_or(Existing);
    for Name in Rest.into_iter().rev() {
        Real.push(Name);
    }
    Real
}
fn Shown(Path: &Path) -> String {
    let Text = Path.to_string_lossy();
    crate::Platform::DisplayPath(&Text).to_owned()
}
impl Places {
    /// Refuses a destination in a folder mounted read-only.
    fn Writable(&self, Located: &Path) -> Outcome<()> {
        let Located = Resolved(Located);
        match self
            .ReadOnly
            .iter()
            .find(|Folder| Located.starts_with(Resolved(Path::new(Folder))))
        {
            Some(Folder) => Err(Fault(
                "Workspace.ReadOnly",
                format!("{Folder} is mounted read-only"),
            )),
            None => Ok(()),
        }
    }
    /// The path an end of a transfer names, when it lies where this device allows.
    fn Locate(&self, Path_: &str, Job: Option<&str>) -> Outcome<PathBuf> {
        let Outside = || {
            Fault(
                "Transfer.Path",
                format!("{Path_} is not in a folder this device allows"),
            )
        };
        let (Root, Located) = match Job {
            Some(Job) => {
                if Job.is_empty()
                    || !Job
                        .chars()
                        .all(|C| C.is_ascii_alphanumeric() || C == '-' || C == '_')
                {
                    return Err(Outside());
                }
                let Root = self.State.join("jobs").join(Job);
                if !Root.is_dir() {
                    return Err(Fault(
                        "Transfer.Path",
                        format!("This device has no directory of the Job {Job}"),
                    ));
                }
                let Relative = Path::new(Path_);
                if Relative.is_absolute() {
                    return Err(Outside());
                }
                (vec![Root.clone()], Root.join(Relative))
            }
            None => {
                let Absolute = Path::new(Path_);
                if !Absolute.is_absolute() {
                    return Err(Fault(
                        "Transfer.Path",
                        format!("{Path_} is not an absolute path"),
                    ));
                }
                (
                    self.Folders.iter().map(PathBuf::from).collect(),
                    Absolute.to_path_buf(),
                )
            }
        };
        let Located = Resolved(&Normal(&Located).ok_or_else(Outside)?);
        Root.iter()
            .map(|Root| Resolved(Root))
            .any(|Root| Located.starts_with(&Root))
            .then_some(Located)
            .ok_or_else(Outside)
    }
}

/// The SHA-256 of a file.
fn FileDigest(Path: &Path) -> std::io::Result<String> {
    let mut File = std::fs::File::open(Path)?;
    let mut Hasher = Sha256::new();
    let mut Buffer = vec![0; 1 << 20];
    loop {
        let Read = File.read(&mut Buffer)?;
        if Read == 0 {
            return Ok(format!("{:x}", Hasher.finalize()));
        }
        Hasher.update(&Buffer[..Read]);
    }
}
/// The files under a folder, by their path relative to it, in order.
fn Walk(Root: &Path, Folder: &Path, Found: &mut Vec<PathBuf>) -> Outcome<()> {
    let mut Entries: Vec<_> = std::fs::read_dir(Folder)
        .map_err(Io)?
        .filter_map(std::result::Result::ok)
        .collect();
    Entries.sort_by_key(std::fs::DirEntry::file_name);
    for Entry in Entries {
        let Type = Entry.file_type().map_err(Io)?;
        let Path = Entry.path();
        if Type.is_dir() {
            Walk(Root, &Path, Found)?;
        } else if Type.is_file() {
            if Found.len() >= ManifestFiles {
                return Err(Fault(
                    "Transfer.Path",
                    format!("A transfer copies at most {ManifestFiles} files"),
                ));
            }
            Found.push(Path.strip_prefix(Root).unwrap_or(&Path).to_path_buf());
        }
    }
    Ok(())
}
fn Relative(Path: &Path) -> String {
    Path.components()
        .map(|Part| Part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}
/// What the source copies.
fn Manifest(Source: &Path) -> Outcome<TransferManifest> {
    let Name = Source
        .file_name()
        .map(|Name| Name.to_string_lossy().into_owned())
        .ok_or_else(|| Fault("Transfer.Path", "The source has no name"))?;
    let Metadata = std::fs::metadata(Source)
        .map_err(|Error| Fault("Transfer.Path", format!("{}: {Error}", Shown(Source))))?;
    let (Directory, Paths) = if Metadata.is_dir() {
        let mut Found = vec![];
        Walk(Source, Source, &mut Found)?;
        (true, Found)
    } else {
        (false, vec![PathBuf::from(&Name)])
    };
    let mut Files = vec![];
    for Path in Paths {
        let Whole = if Directory {
            Source.join(&Path)
        } else {
            Source.to_path_buf()
        };
        Files.push(TransferFile {
            Path: Relative(&Path),
            Bytes: std::fs::metadata(&Whole).map_err(Io)?.len(),
            Sha256: FileDigest(&Whole).map_err(Io)?,
        });
    }
    Ok(TransferManifest {
        Bytes: Files.iter().map(|File| File.Bytes).sum(),
        Name,
        Directory,
        Files,
    })
}
/// Where a file of the manifest is under `root`, the source or the partial destination.
fn Under(Root: &Path, Manifest: &TransferManifest, File: &TransferFile) -> PathBuf {
    if Manifest.Directory {
        File.Path
            .split('/')
            .fold(Root.to_path_buf(), |Path, Name| Path.join(Name))
    } else {
        Root.to_path_buf()
    }
}
fn Chunks(Bytes: u64) -> u64 {
    Bytes.div_ceil(ChunkBytes).max(1)
}
fn ChunkSize(Bytes: u64, Index: u64) -> u64 {
    Bytes.saturating_sub(Index * ChunkBytes).min(ChunkBytes)
}
/// Every chunk of a manifest: file, index and size.
fn Every(Manifest: &TransferManifest) -> Vec<(u64, u64, u64)> {
    Manifest
        .Files
        .iter()
        .enumerate()
        .flat_map(|(Position, File)| {
            (0..Chunks(File.Bytes))
                .map(move |Index| (Position as u64, Index, ChunkSize(File.Bytes, Index)))
        })
        .collect()
}
fn ReadChunk(Path: &Path, Index: u64, Size: u64) -> std::io::Result<Vec<u8>> {
    let mut File = std::fs::File::open(Path)?;
    File.seek(SeekFrom::Start(Index * ChunkBytes))?;
    let mut Bytes = vec![0; Size as usize];
    File.read_exact(&mut Bytes)?;
    Ok(Bytes)
}
fn WriteChunk(Path: &Path, Index: u64, Bytes: &[u8]) -> std::io::Result<()> {
    let mut File = std::fs::OpenOptions::new().write(true).open(Path)?;
    File.seek(SeekFrom::Start(Index * ChunkBytes))?;
    File.write_all(Bytes)?;
    File.sync_data()
}

/// The preview of this device's end: the source with its manifest, or the
/// path the destination will have.
pub fn Prepare(Places: &Places, Call: &ToolCall) -> Outcome<TransferSide> {
    let Asked: Arguments = serde_json::from_value(Call.Arguments.clone())
        .map_err(|Error| Fault("Request.Invalid", Error.to_string()))?;
    let Located = Places.Locate(&Asked.Path, Asked.Job.as_deref())?;
    match Asked.Role.as_str() {
        "Send" => Ok(TransferSide {
            Manifest: Some(Manifest(&Located)?),
            Path: Shown(&Located),
        }),
        "Receive" => {
            Places.Writable(&Located)?;
            let Name = Asked
                .Name
                .as_deref()
                .filter(|Name| !Name.is_empty() && !Name.contains(['/', '\\']) && *Name != "..")
                .ok_or_else(|| Fault("Request.Invalid", "The transfer names no file"))?;
            let Destination = if Located.is_dir() {
                Located.join(Name)
            } else {
                Located
            };
            Vacant(
                &Destination,
                Asked.Directory == Some(true),
                Asked.Replace.as_ref(),
            )?;
            Ok(TransferSide {
                Path: Shown(&Destination),
                Manifest: None,
            })
        }
        _ => Err(Fault("Request.Invalid", "A transfer sends or receives")),
    }
}
/// Whether the destination may be written: absent, or the file `replace` names.
fn Vacant(Destination: &Path, Directory: bool, Replace: Option<&TransferReplace>) -> Outcome<()> {
    if !Destination.exists() {
        return Ok(());
    }
    let Conflict = || {
        Fault(
            "Transfer.Conflict",
            format!("{} exists", Shown(Destination)),
        )
    };
    if Directory || Destination.is_dir() {
        return Err(Conflict());
    }
    match Replace {
        Some(Replace) if FileDigest(Destination).map_err(Io)? == Replace.Sha256 => Ok(()),
        _ => Err(Conflict()),
    }
}

/// The operations of a transfer, spoken with this device's credential.
struct Link<'a> {
    Speaker: &'a Client,
    Device: &'a str,
    Transfer: &'a str,
    Stop: watch::Receiver<bool>,
}
impl Link<'_> {
    fn Stopped(&self) -> bool {
        *self.Stop.borrow()
    }
    /// Waits `time`, or less when the transfer is cancelled; whether it was.
    async fn Wait(&self, Time: Duration) -> bool {
        let mut Stop = self.Stop.clone();
        tokio::select! {
            () = tokio::time::sleep(Time) => self.Stopped(),
            _ = Stop.wait_for(|Stopped| *Stopped) => true,
        }
    }
    fn Endpoint(
        &self,
        Operation_: Operation,
        Chunk: Option<(u64, u64)>,
    ) -> Outcome<crate::Registry::Endpoint> {
        let mut Parameters = vec![
            ("DeviceId", Identifier(self.Device)),
            ("TransferId", Identifier(self.Transfer)),
        ];
        if let Some((File, Index)) = Chunk {
            Parameters.push(("File", Number(File)));
            Parameters.push(("Chunk", Number(Index)));
        }
        Operation_.Endpoint(&Parameters).map_err(Wire)
    }
    /// Retries what fails because the Host cannot be reached.
    async fn Retried<T, F, R>(&self, Call: F) -> Outcome<T>
    where
        F: Fn() -> R,
        R: std::future::Future<Output = Result<T, Failure>>,
    {
        loop {
            match Call().await {
                Ok(Value) => return Ok(Value),
                Err(Error) if Error.Disconnected() => {
                    if self.Wait(Full).await {
                        return Err(Cancelled());
                    }
                }
                Err(Error) => return Err(Wire(Error)),
            }
        }
    }
    async fn Progress(&self) -> Outcome<TransferProgress> {
        let Endpoint = self.Endpoint(Operation::TransferProgress, None)?;
        let Value = self
            .Retried(|| self.Speaker.Json(&Endpoint, None, None, None))
            .await?;
        serde_json::from_value(Value).map_err(|Error| Fault("Protocol.Invalid", Error.to_string()))
    }
    async fn Report(&self, Report: TransferReport) -> Outcome<()> {
        let Endpoint = self.Endpoint(Operation::ReportTransfer, None)?;
        let Body = json!(Report);
        self.Retried(|| self.Speaker.Json(&Endpoint, Some(Body.clone()), None, None))
            .await
            .map(|_| ())
    }
    async fn Upload(&self, File: u64, Index: u64, Bytes: Vec<u8>) -> Result<(), Failure> {
        let Endpoint = self
            .Endpoint(Operation::UploadTransferChunk, Some((File, Index)))
            .map_err(|Fault| Failure::New(&Fault.Code, Fault.Message))?;
        self.Speaker.PutBytes(&Endpoint, Bytes).await.map(|_| ())
    }
    async fn Download(&self, File: u64, Index: u64) -> Outcome<(Vec<u8>, Option<String>)> {
        let Endpoint = self.Endpoint(Operation::DownloadTransferChunk, Some((File, Index)))?;
        self.Retried(|| self.Speaker.GetBytes(&Endpoint, ChunkBytes))
            .await
    }
    /// A connection through the Host to the other end, once both are there.
    async fn Bridge(&self) -> std::io::Result<Stream_> {
        let Endpoint = self
            .Endpoint(Operation::BridgeTransfer, None)
            .map_err(|Fault| std::io::Error::other(Fault.Message))?;
        let mut Upgraded = self
            .Speaker
            .Upgrade(&Endpoint, BridgeProtocol)
            .await
            .map_err(|Error| std::io::Error::other(Error.Code))?;
        // The Host writes `.` while it waits and `!` when the other end came.
        loop {
            let mut Byte = [0; 1];
            Upgraded.read_exact(&mut Byte).await?;
            match Byte[0] {
                b'.' => {}
                b'!' => return Ok(Box::new(Upgraded)),
                _ => return Err(std::io::Error::other("The bridge answered otherwise")),
            }
        }
    }
    async fn Acknowledge(&self, File: u64, Index: u64, Bytes: &[u8]) -> Outcome<()> {
        let Endpoint = self.Endpoint(Operation::AcknowledgeTransferChunk, Some((File, Index)))?;
        let Body = json!(TransferChunkReceipt {
            Bytes: Bytes.len() as u64,
            Sha256: format!("{:x}", Sha256::digest(Bytes)),
        });
        self.Retried(|| self.Speaker.Json(&Endpoint, Some(Body.clone()), None, None))
            .await
            .map(|_| ())
    }
}
fn Cancelled() -> DeviceFault {
    Fault("Run.Cancelled", "The transfer was cancelled")
}
fn Ended(State: TransferState) -> DeviceFault {
    Fault("Transfer.Ended", format!("The transfer ended: {State:?}"))
}

/// Runs this device's end of a transfer until it is done or cancelled.
pub async fn Run(
    Places: &Places,
    Speaker: &Client,
    Device: &str,
    Call: &ToolCall,
    Stop: watch::Receiver<bool>,
) -> Outcome<ToolResult> {
    let Asked: Arguments = serde_json::from_value(Call.Arguments.clone())
        .map_err(|Error| Fault("Request.Invalid", Error.to_string()))?;
    let (Some(Transfer), Some(Manifest)) = (&Asked.Transfer, &Asked.Manifest) else {
        return Err(Fault("Request.Invalid", "The call names no transfer"));
    };
    let Link = Link {
        Speaker,
        Device,
        Transfer,
        Stop,
    };
    let Content = match Asked.Role.as_str() {
        "Send" => {
            Send(
                Places,
                &Link,
                Path::new(&Asked.Path),
                Manifest,
                Asked.Direct.clone(),
            )
            .await?
        }
        "Receive" => {
            Places.Writable(Path::new(&Asked.Path))?;
            Receive(
                Places,
                &Link,
                Path::new(&Asked.Path),
                Manifest,
                Asked.Replace.as_ref(),
                Asked.Direct.clone(),
            )
            .await?
        }
        _ => return Err(Fault("Request.Invalid", "A transfer sends or receives")),
    };
    Ok(Answer(Call, Content))
}

/// The source: offers its chunks directly, and sends to the Host what the
/// destination has not had once it goes through the Host.
async fn Send(
    Places: &Places,
    Link: &Link<'_>,
    Source: &Path,
    Manifest: &TransferManifest,
    Direct: Option<Direct>,
) -> Outcome<Value> {
    let Files: Vec<PathBuf> = Manifest
        .Files
        .iter()
        .map(|File| Under(Source, Manifest, File))
        .collect();
    let Files = Arc::new(Files);
    let (Done, Serving) = watch::channel(false);
    let Secrets = Direct
        .as_ref()
        .and_then(|Direct| Some((Direct.Ticket.clone(), Secret(&Direct.Key)?)));
    let Offered = match Secrets {
        Some((Ticket, Key)) => match Listen(Places.Port).await {
            Ok(Port) => {
                crate::DeviceStateLock(Offers()).insert(
                    Ticket.clone(),
                    Offer_ {
                        Key,
                        Files: Files.clone(),
                        Until: Instant::now() + TicketLife,
                        Done: Serving,
                    },
                );
                Link.Report(TransferReport {
                    Offer: Some(TransferOffer {
                        Endpoints: Endpoints(Port, &Places.Addresses),
                    }),
                    Relay: None,
                    Endpoint: None,
                })
                .await?;
                Some(Ticket)
            }
            Err(_) => {
                Link.Report(TransferReport {
                    Offer: None,
                    Relay: Some(true),
                    Endpoint: None,
                })
                .await?;
                None
            }
        },
        None => None,
    };
    // While the transfer runs, the source also waits for the destination
    // at the bridge, and waits again when a bridged connection ends.
    let Bridging = async {
        if Offered.is_none() {
            return std::future::pending().await;
        }
        loop {
            match Link.Bridge().await {
                Ok(Met) => {
                    if Answer_(Met).await.is_err() {
                        crate::Diagnostic(format_args!("Device transfer cleanup failed"));
                    }
                }
                Err(_) => {
                    if Link.Wait(BridgeRetry).await {
                        return std::future::pending().await;
                    }
                }
            }
        }
    };
    let Sending = async {
        loop {
            if Link.Stopped() {
                return Err(Cancelled());
            }
            let Progress = Link.Progress().await?;
            if Progress.Transfer.State != TransferState::Running {
                return Err(Ended(Progress.Transfer.State));
            }
            let Known: BTreeSet<(u64, u64)> = Progress
                .Chunks
                .iter()
                .map(|Chunk| (Chunk.File, Chunk.Index))
                .collect();
            let Missing: Vec<(u64, u64, u64)> = Every(Manifest)
                .into_iter()
                .filter(|(File, Index, _)| !Known.contains(&(*File, *Index)))
                .collect();
            if Missing.is_empty() {
                return Ok(json!({"Sent": Every(Manifest).len()}));
            }
            if Progress.Transfer.Mode != TransferMode::Relay {
                // The destination takes the chunks itself.
                if Link.Wait(Poll * 2).await {
                    return Err(Cancelled());
                }
                continue;
            }
            for (File, Index, Size) in Missing {
                let Path = Files[File as usize].clone();
                let Bytes = tokio::task::spawn_blocking(move || ReadChunk(&Path, Index, Size))
                    .await
                    .map_err(|Error| Fault("Tool.Join", Error.to_string()))?
                    .map_err(|Error| {
                        Fault("Transfer.Mismatch", format!("The source changed: {Error}"))
                    })?;
                loop {
                    match Link.Upload(File, Index, Bytes.clone()).await {
                        Ok(()) => break,
                        Err(Error)
                            if Error.Code == "Transfer.QuotaFull" || Error.Disconnected() =>
                        {
                            if Link.Wait(Full).await {
                                return Err(Cancelled());
                            }
                        }
                        Err(Error) => return Err(Wire(Error)),
                    }
                }
                if Link.Stopped() {
                    return Err(Cancelled());
                }
            }
        }
    };
    let Result = tokio::select! {
        Result = Sending => Result,
        Never = Bridging => Never,
    };
    Done.send_replace(true);
    if let Some(Ticket) = Offered {
        crate::DeviceStateLock(Offers()).remove(&Ticket);
    }
    Result
}

/// A transfer this device serves directly.
struct Offer_ {
    Key: [u8; 32],
    Files: Arc<Vec<PathBuf>>,
    /// New connections are accepted until then.
    Until: Instant,
    /// Turns true when the transfer ends here.
    Done: watch::Receiver<bool>,
}
/// The transfers this device serves directly, by ticket.
fn Offers() -> &'static Mutex<HashMap<String, Offer_>> {
    static Held: OnceLock<Mutex<HashMap<String, Offer_>>> = OnceLock::new();
    Held.get_or_init(Default::default)
}
/// The port this process accepts direct transfers on, once it listens.
static Listening: tokio::sync::Mutex<Option<u16>> = tokio::sync::Mutex::const_new(None);
/// Whether this process also listens on IPv6.
static ListeningV6: AtomicBool = AtomicBool::new(false);

/// Listens on every interface, on `port` or any port, for the transfers of
/// this process; answers the port. The listener serves every later transfer.
async fn Listen(Port: Option<u16>) -> std::io::Result<u16> {
    let mut Held = Listening.lock().await;
    if let Some(Bound) = *Held {
        return Ok(Bound);
    }
    // Port zero asks the OS to allocate an ephemeral port.
    let V4 = TcpListener::bind((Ipv4Addr::UNSPECIFIED, Port.unwrap_or_default())).await?;
    let Bound = V4.local_addr()?.port();
    tokio::spawn(Accept(V4));
    if let Ok(V6) = ListenV6(Bound) {
        ListeningV6.store(true, Ordering::Relaxed);
        tokio::spawn(Accept(V6));
    }
    *Held = Some(Bound);
    Ok(Bound)
}
/// An IPv6 listener beside the IPv4 one on the same port.
fn ListenV6(Port: u16) -> std::io::Result<TcpListener> {
    use socket2::{Domain, Socket, Type};
    let Opened = Socket::new(Domain::IPV6, Type::STREAM, None)?;
    Opened.set_only_v6(true)?;
    Opened.set_nonblocking(true)?;
    Opened.bind(&SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), Port).into())?;
    Opened.listen(64)?;
    TcpListener::from_std(Opened.into())
}
async fn Accept(Listener: TcpListener) {
    loop {
        match Listener.accept().await {
            Ok((Stream, _)) => {
                tokio::spawn(Answer_(Stream));
            }
            Err(_) => tokio::time::sleep(Poll).await,
        }
    }
}
/// The addresses at which other devices may reach this one on `port`: its
/// interfaces, except loopback and link-local ones, and the addresses its
/// operator registered.
fn Endpoints(Port: u16, Registered: &[String]) -> Vec<String> {
    let V6 = ListeningV6.load(Ordering::Relaxed);
    let mut Found: Vec<String> = Interfaces()
        .into_iter()
        .filter(|Address| V6 || Address.is_ipv4())
        .map(|Address| SocketAddr::new(Address, Port).to_string())
        .collect();
    Found.extend(Registered.iter().cloned());
    let mut Seen = BTreeSet::new();
    Found.retain(|Endpoint| Seen.insert(Endpoint.clone()));
    Found.truncate(64);
    Found
}

/// The addresses of this device's interfaces that other devices may reach:
/// all but loopback, link-local and unspecified ones.
pub fn Interfaces() -> Vec<IpAddr> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|Interface| !Interface.is_loopback())
        .map(|Interface| Interface.ip())
        .filter(|Address| match Address {
            IpAddr::V4(Address) => !Address.is_link_local() && !Address.is_unspecified(),
            IpAddr::V6(Address) => {
                (Address.segments()[0] & 0xffc0) != 0xfe80 && !Address.is_unspecified()
            }
        })
        .collect()
}

/// The 32 bytes of a key in hex.
fn Secret(Hex: &str) -> Option<[u8; 32]> {
    if Hex.len() != 64 {
        return None;
    }
    let mut Key = [0; 32];
    for (Position, Byte) in Key.iter_mut().enumerate() {
        *Byte = u8::from_str_radix(Hex.get(Position * 2..Position * 2 + 2)?, 16).ok()?;
    }
    Some(Key)
}
/// HMAC-SHA256 of `label` and `challenge` under the transfer's key.
fn Mac(Key: &[u8; 32], Label: &[u8], Challenge: &[u8; 16]) -> hmac::Tag {
    hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA256, Key),
        &[Label, Challenge].concat(),
    )
}
/// The key that seals the chunks of one connection.
fn Sealing(Key: &[u8; 32], Challenge: &[u8; 16]) -> LessSafeKey {
    let Derived = Mac(Key, b"Data", Challenge);
    LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, Derived.as_ref()).expect("a 32-byte key"))
}
/// Each chunk of a connection has its own nonce: its file and its index.
fn ChunkNonce(File: u64, Index: u64) -> Nonce {
    let mut Bytes = [0; 12];
    Bytes[..4].copy_from_slice(&(File as u32).to_be_bytes());
    Bytes[4..].copy_from_slice(&Index.to_be_bytes());
    Nonce::assume_unique_for_key(Bytes)
}

/// One direct connection: the ticket and a challenge, answered with the
/// proof of the key; then requests of `file index` lines, each answered with
/// the length and the sealed bytes of the chunk.
async fn Answer_(Stream: impl Io) -> std::io::Result<()> {
    let (Reader, mut Writer) = tokio::io::split(Stream);
    let mut Reader = BufReader::new(Reader);
    let mut Presented = String::new();
    let mut Challenge = [0; 16];
    tokio::time::timeout(Reach, async {
        (&mut Reader).take(256).read_line(&mut Presented).await?;
        Reader.read_exact(&mut Challenge).await?;
        std::io::Result::Ok(())
    })
    .await
    .map_err(|_| std::io::Error::other("No ticket"))??;
    let Found = {
        let mut Held = crate::DeviceStateLock(Offers());
        Held.retain(|_, Offer| !*Offer.Done.borrow());
        Held.get(Presented.trim_end())
            .filter(|Offer| Offer.Until > Instant::now())
            .map(|Offer| (Offer.Key, Offer.Files.clone(), Offer.Done.clone()))
    };
    let Some((Key, Files, mut Done)) = Found else {
        return Ok(());
    };
    Writer
        .write_all(Mac(&Key, b"Proof", &Challenge).as_ref())
        .await?;
    let Sealer = Sealing(&Key, &Challenge);
    let Serve = async {
        let mut Line = String::new();
        loop {
            Line.clear();
            if (&mut Reader).take(64).read_line(&mut Line).await? == 0 {
                return Ok(());
            }
            let mut Parts = Line.split_whitespace().map(str::parse::<u64>);
            let (Some(Ok(File)), Some(Ok(Index))) = (Parts.next(), Parts.next()) else {
                return Ok(());
            };
            let Some(Path) = Files.get(File as usize).cloned() else {
                return Ok(());
            };
            let Size = ChunkSize(std::fs::metadata(&Path)?.len(), Index);
            let mut Bytes = tokio::task::spawn_blocking(move || ReadChunk(&Path, Index, Size))
                .await
                .map_err(std::io::Error::other)??;
            Sealer
                .seal_in_place_append_tag(ChunkNonce(File, Index), Aad::empty(), &mut Bytes)
                .map_err(|_| std::io::Error::other("The chunk could not be sealed"))?;
            Writer
                .write_all(&(Bytes.len() as u64).to_be_bytes())
                .await?;
            Writer.write_all(&Bytes).await?;
        }
    };
    tokio::select! {
        Served = Serve => Served,
        _ = Done.wait_for(|Done| *Done) => Ok(()),
    }
}
/// A connection to the source of a direct transfer that proved its key.
struct Direct_ {
    Stream: Stream_,
    Opener: LessSafeKey,
}
impl Direct_ {
    async fn Open(Endpoint: &str, Ticket: &str, Key: &[u8; 32]) -> std::io::Result<Self> {
        let Stream = TcpStream::connect(Endpoint).await?;
        Self::Over(Box::new(Stream), Ticket, Key).await
    }
    /// Proves the source over a connection made already.
    async fn Over(mut Stream: Stream_, Ticket: &str, Key: &[u8; 32]) -> std::io::Result<Self> {
        let mut Challenge = [0; 16];
        SystemRandom::new()
            .fill(&mut Challenge)
            .map_err(|_| std::io::Error::other("No randomness"))?;
        Stream.write_all(format!("{Ticket}\n").as_bytes()).await?;
        Stream.write_all(&Challenge).await?;
        let mut Proof = [0; 32];
        Stream.read_exact(&mut Proof).await?;
        hmac::verify(
            &hmac::Key::new(hmac::HMAC_SHA256, Key),
            &[b"Proof".as_slice(), &Challenge].concat(),
            &Proof,
        )
        .map_err(|_| std::io::Error::other("The source does not hold the key"))?;
        Ok(Self {
            Stream,
            Opener: Sealing(Key, &Challenge),
        })
    }
    async fn Fetch(&mut self, File: u64, Index: u64, Size: u64) -> std::io::Result<Vec<u8>> {
        self.Stream
            .write_all(format!("{File} {Index}\n").as_bytes())
            .await?;
        let Read = async {
            let mut Length = [0; 8];
            self.Stream.read_exact(&mut Length).await?;
            let Tag = CHACHA20_POLY1305.tag_len() as u64;
            if u64::from_be_bytes(Length) != Size + Tag {
                return Err(std::io::Error::other("The chunk has another size"));
            }
            let mut Bytes = vec![0; (Size + Tag) as usize];
            self.Stream.read_exact(&mut Bytes).await?;
            let Opened = self
                .Opener
                .open_in_place(ChunkNonce(File, Index), Aad::empty(), &mut Bytes)
                .map_err(|_| std::io::Error::other("The chunk was altered"))?
                .len();
            Bytes.truncate(Opened);
            Ok(Bytes)
        };
        tokio::time::timeout(Duration::from_secs(120), Read)
            .await
            .map_err(|_| std::io::Error::other("The source stopped sending"))?
    }
}
/// Tries every endpoint at once, and the bridge a little later: the first
/// connection to prove the key, with its endpoint when it is direct; none
/// when nothing does in the time allowed.
async fn Reach_(
    Link: &Link<'_>,
    Endpoints: &[String],
    Ticket: &str,
    Key: &[u8; 32],
) -> Option<(Direct_, Option<String>)> {
    let mut Trying = JoinSet::new();
    for Endpoint in Endpoints {
        let (Endpoint, Ticket, Key) = (Endpoint.clone(), Ticket.to_owned(), *Key);
        Trying.spawn(async move {
            let Opened = Direct_::Open(&Endpoint, &Ticket, &Key).await;
            (Endpoint, Opened)
        });
    }
    let Bridged = async {
        tokio::time::sleep(BridgeAfter).await;
        let Met = tokio::time::timeout(BridgeWait, Link.Bridge())
            .await
            .map_err(|_| std::io::Error::other("The source did not come"))??;
        Direct_::Over(Met, Ticket, Key).await
    };
    tokio::pin!(Bridged);
    let Deadline = tokio::time::sleep(Reach);
    tokio::pin!(Deadline);
    let (mut DirectOver, mut BridgeOver) = (Endpoints.is_empty(), false);
    while !(DirectOver && BridgeOver) {
        tokio::select! {
            Joined = Trying.join_next(), if !DirectOver => match Joined {
                Some(Ok((Endpoint, Ok(Opened)))) => {
                    Trying.abort_all();
                    return Some((Opened, Some(Endpoint)));
                }
                Some(_) => {}
                None => DirectOver = true,
            },
            Opened = &mut Bridged, if !BridgeOver => match Opened {
                Ok(Opened) => {
                    Trying.abort_all();
                    return Some((Opened, None));
                }
                Err(_) => BridgeOver = true,
            },
            () = &mut Deadline, if !DirectOver => {
                Trying.abort_all();
                DirectOver = true;
            }
        }
    }
    None
}

/// The partial destination beside the destination.
fn Partial(Destination: &Path, Transfer: &str) -> Outcome<PathBuf> {
    let Name = Destination
        .file_name()
        .map(|Name| Name.to_string_lossy().into_owned())
        .ok_or_else(|| Fault("Transfer.Path", "The destination has no name"))?;
    let Parent = Destination
        .parent()
        .ok_or_else(|| Fault("Transfer.Path", "The destination has no folder"))?;
    Ok(Parent.join(format!(
        ".{Name}.{}.part",
        &Transfer[..Transfer.len().min(8)]
    )))
}
/// Creates the files of the partial destination at their sizes; what was
/// written before stays.
fn Lay(Part: &Path, Manifest: &TransferManifest) -> std::io::Result<()> {
    if Manifest.Directory {
        std::fs::create_dir_all(Part)?;
    } else if let Some(Parent) = Part.parent() {
        std::fs::create_dir_all(Parent)?;
    }
    for File in &Manifest.Files {
        let Path = Under(Part, Manifest, File);
        if let Some(Parent) = Path.parent() {
            std::fs::create_dir_all(Parent)?;
        }
        let Opened = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&Path)?;
        if Opened.metadata()?.len() != File.Bytes {
            Opened.set_len(File.Bytes)?;
        }
    }
    Ok(())
}
/// Where a finished destination records its answer, so that a call sent
/// again is answered the same.
fn Record(Places: &Places, Transfer: &str) -> PathBuf {
    Places
        .State
        .join("transfers")
        .join(format!("{Transfer}.json"))
}

/// The destination: takes every chunk, directly when it can, checks each
/// file and places the whole once all match.
async fn Receive(
    Places: &Places,
    Link: &Link<'_>,
    Destination: &Path,
    Manifest: &TransferManifest,
    Replace: Option<&TransferReplace>,
    Direct: Option<Direct>,
) -> Outcome<Value> {
    let Recorded = Record(Places, Link.Transfer);
    if let Ok(Bytes) = std::fs::read(&Recorded)
        && let Ok(Value) = serde_json::from_slice::<Value>(&Bytes)
    {
        return Ok(Value);
    }
    let Part = Partial(Destination, Link.Transfer)?;
    {
        let (Part, Manifest) = (Part.clone(), Manifest.clone());
        tokio::task::spawn_blocking(move || Lay(&Part, &Manifest))
            .await
            .map_err(|Error| Fault("Tool.Join", Error.to_string()))?
            .map_err(Io)?;
    }
    let Paths: Vec<PathBuf> = Manifest
        .Files
        .iter()
        .map(|File| Under(&Part, Manifest, File))
        .collect();
    let Write = |File: u64, Index: u64, Bytes: Vec<u8>| {
        let Path = Paths[File as usize].clone();
        async move {
            tokio::task::spawn_blocking(move || WriteChunk(&Path, Index, &Bytes))
                .await
                .map_err(|Error| Fault("Tool.Join", Error.to_string()))?
                .map_err(Io)
        }
    };
    let Secrets = Direct
        .as_ref()
        .and_then(|Direct| Some((Direct.Ticket.clone(), Secret(&Direct.Key)?)));
    let mut Connection: Option<Direct_> = None;
    let mut DirectFailed = Secrets.is_none();
    let Began = Instant::now();
    let mut Mode;
    loop {
        if Link.Stopped() {
            return Err(Cancelled());
        }
        let Progress = Link.Progress().await?;
        if Progress.Transfer.State != TransferState::Running {
            return Err(Ended(Progress.Transfer.State));
        }
        Mode = Progress.Transfer.Mode.clone();
        let Delivered: BTreeSet<(u64, u64)> = Progress
            .Chunks
            .iter()
            .filter(|Chunk| Chunk.State == TransferChunkState::Delivered)
            .map(|Chunk| (Chunk.File, Chunk.Index))
            .collect();
        let Staged: BTreeMap<(u64, u64), String> = Progress
            .Chunks
            .iter()
            .filter(|Chunk| Chunk.State == TransferChunkState::Staged)
            .map(|Chunk| ((Chunk.File, Chunk.Index), Chunk.Sha256.clone()))
            .collect();
        let Missing: Vec<(u64, u64, u64)> = Every(Manifest)
            .into_iter()
            .filter(|(File, Index, _)| !Delivered.contains(&(*File, *Index)))
            .collect();
        if Missing.is_empty() {
            break;
        }
        if Mode != TransferMode::Relay && !DirectFailed {
            if Connection.is_none() {
                match (&Progress.Offer, &Secrets) {
                    (Some(Offer), Some((Ticket, Key))) => {
                        match Reach_(Link, &Offer.Endpoints, Ticket, Key).await {
                            Some((Opened, Endpoint)) => {
                                // The Host records a bridge itself.
                                if Endpoint.is_some() {
                                    Link.Report(TransferReport {
                                        Offer: None,
                                        Relay: None,
                                        Endpoint,
                                    })
                                    .await?;
                                }
                                Connection = Some(Opened);
                            }
                            None => DirectFailed = true,
                        }
                    }
                    (None, Some(_)) if Began.elapsed() < Reach => {
                        if Link.Wait(Poll).await {
                            return Err(Cancelled());
                        }
                        continue;
                    }
                    _ => DirectFailed = true,
                }
            }
            if let Some(Opened) = Connection.as_mut() {
                for (File, Index, Size) in &Missing {
                    if Link.Stopped() {
                        return Err(Cancelled());
                    }
                    match Opened.Fetch(*File, *Index, *Size).await {
                        Ok(Bytes) => {
                            Write(*File, *Index, Bytes.clone()).await?;
                            Link.Acknowledge(*File, *Index, &Bytes).await?;
                        }
                        Err(_) => {
                            DirectFailed = true;
                            break;
                        }
                    }
                }
            }
            if DirectFailed {
                Connection = None;
                Link.Report(TransferReport {
                    Offer: None,
                    Relay: Some(true),
                    Endpoint: None,
                })
                .await?;
            }
            continue;
        }
        let mut Took = false;
        for (File, Index, Size) in &Missing {
            let Some(Expected) = Staged.get(&(*File, *Index)) else {
                continue;
            };
            if Link.Stopped() {
                return Err(Cancelled());
            }
            let (Bytes, _) = Link.Download(*File, *Index).await?;
            if Bytes.len() as u64 != *Size || format!("{:x}", Sha256::digest(&Bytes)) != *Expected {
                return Err(Fault(
                    "Transfer.Mismatch",
                    "A chunk differs from the one the source sent",
                ));
            }
            Write(*File, *Index, Bytes.clone()).await?;
            Link.Acknowledge(*File, *Index, &Bytes).await?;
            Took = true;
        }
        if !Took && Link.Wait(Poll).await {
            return Err(Cancelled());
        }
    }
    // Every file is checked before the whole is placed.
    let (Checked, Paths_) = (Manifest.clone(), Paths.clone());
    let Mismatch = tokio::task::spawn_blocking(move || {
        Checked
            .Files
            .iter()
            .zip(&Paths_)
            .find(|(File, Path)| FileDigest(Path).ok().as_deref() != Some(File.Sha256.as_str()))
            .map(|(File, _)| File.Path.clone())
    })
    .await
    .map_err(|Error| Fault("Tool.Join", Error.to_string()))?;
    if let Some(File) = Mismatch {
        let Cleanup = if Manifest.Directory {
            std::fs::remove_dir_all(&Part)
        } else {
            std::fs::remove_file(&Part)
        };
        if let Err(Error) = Cleanup {
            crate::Diagnostic(format_args!(
                "Failed to discard mismatched transfer ({})",
                Error.kind()
            ));
        }
        return Err(Fault(
            "Transfer.Mismatch",
            format!("{File} differs from the source's SHA-256"),
        ));
    }
    Vacant(Destination, Manifest.Directory, Replace)?;
    std::fs::rename(&Part, Destination).map_err(Io)?;
    let Content = json!({
        "Path": Shown(Destination),
        "Files": Manifest.Files.len(),
        "Bytes": Manifest.Bytes,
        "Mode": Mode,
    });
    if let Some(Folder) = Recorded.parent() {
        std::fs::create_dir_all(Folder).map_err(Io)?;
    }
    crate::Durable::ReplaceFile(&Recorded, Content.to_string().as_bytes()).map_err(Io)?;
    Ok(Content)
}
