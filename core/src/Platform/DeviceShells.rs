//! The shells of this device: interactive terminals under its operator's
//! account. Each keeps its latest output by absolute cursor, so a reader that
//! comes back later, after a lost connection or a restarted Host, goes on
//! where it stopped; inputs carry keys, so a repeated one is written once.
use crate::Project::FolderWorkspace;
use ArmillaryProtocol::{
    DeviceFault, DeviceReply, DeviceShellList, DeviceShellOperation, DeviceShellView, PtySize,
    PtyState, ToolCall,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use portable_pty::{ChildKiller, MasterPty, NativePtySystem, PtySystem};
use std::{
    collections::{HashMap, VecDeque},
    io::{Read, Write},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};
use tokio::sync::watch;

/// The output a shell keeps.
const Retained: usize = 1 << 20;
/// The most output one read answers.
const Page: usize = 64 << 10;
/// The input keys a shell remembers.
const Keys: usize = 256;
/// How long an ended shell stays readable.
const Kept: Duration = Duration::from_secs(600);

struct Output {
    Bytes: VecDeque<u8>,
    /// The cursor of the first byte held.
    First: u64,
    State: PtyState,
    ExitCode: Option<u64>,
    Ended: Option<Instant>,
    Applied: u64,
    Keys: VecDeque<String>,
    Size: PtySize,
}
impl Output {
    fn Next(&self) -> u64 {
        self.First + self.Bytes.len() as u64
    }
}
struct Shell {
    Id: String,
    Program: String,
    Cwd: String,
    StartedAt: String,
    Output: Mutex<Output>,
    /// The cursor after the last byte, each time output comes or the shell ends.
    Changed: watch::Sender<u64>,
    Writer: Mutex<Box<dyn Write + Send>>,
    Master: Mutex<Box<dyn MasterPty + Send>>,
    Killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
}
impl Shell {
    fn Held(&self) -> std::sync::MutexGuard<'_, Output> {
        crate::DeviceStateLock(&self.Output)
    }
    /// The shell with the output from `after`, at most one page.
    fn View(&self, After: Option<u64>) -> DeviceShellView {
        let Held = self.Held();
        let Next = Held.Next();
        let (From, Until, Data, Gap) = match After {
            Some(After) => {
                let From = After.clamp(Held.First, Next);
                let Start = (From - Held.First) as usize;
                let End = (Start + Page).min(Held.Bytes.len());
                let Bytes: Vec<u8> = Held.Bytes.range(Start..End).copied().collect();
                (
                    From,
                    From + Bytes.len() as u64,
                    STANDARD.encode(&Bytes),
                    After < Held.First,
                )
            }
            None => (Next, Next, String::new(), false),
        };
        DeviceShellView {
            Id: self.Id.clone(),
            State: Held.State.clone(),
            Program: self.Program.clone(),
            Cwd: self.Cwd.clone(),
            Size: Held.Size.clone(),
            FirstCursor: From.to_string(),
            NextCursor: Until.to_string(),
            Data,
            Gap,
            Applied: Held.Applied,
            ExitCode: Held.ExitCode,
            StartedAt: self.StartedAt.clone(),
        }
    }
    fn Stop(&self) {
        if crate::DeviceStateLock(&self.Killer).kill().is_err() {
            crate::Diagnostic(format_args!("Device shell cleanup failed"));
        }
        let mut Held = self.Held();
        if Held.State == PtyState::Running {
            Held.State = PtyState::Cancelled;
            Held.Ended = Some(Instant::now());
        }
        let Next = Held.Next();
        drop(Held);
        self.Changed.send_replace(Next);
    }
}

fn Shells() -> &'static Mutex<HashMap<String, Arc<Shell>>> {
    static Held: OnceLock<Mutex<HashMap<String, Arc<Shell>>>> = OnceLock::new();
    Held.get_or_init(Default::default)
}
fn Listed() -> Vec<Arc<Shell>> {
    let mut Held = crate::DeviceStateLock(Shells());
    Held.retain(|_, Shell| {
        Shell
            .Held()
            .Ended
            .is_none_or(|Ended| Ended.elapsed() < Kept)
    });
    Held.values().cloned().collect()
}
fn Find(Id: &str) -> Option<Arc<Shell>> {
    Listed().into_iter().find(|Shell| Shell.Id == Id)
}
/// Ends every shell, when the operator no longer allows them.
pub fn StopAll() {
    for Shell in Listed() {
        if Shell.Held().State == PtyState::Running {
            Shell.Stop();
        }
    }
}

fn Fault(Code: &str, Message: impl Into<String>) -> DeviceFault {
    FolderWorkspace::Fault(Code, Message.into())
}
type Answer = Result<DeviceReply, DeviceFault>;
fn Shown(View: DeviceShellView) -> Answer {
    Ok(DeviceReply {
        Preview: None,
        Result: None,
        Fault: None,
        Context: None,
        Running: None,
        Transfer: None,
        Shell: Some(View),
        Shells: None,
    })
}

/// The program a shell runs when none is named.
fn DefaultProgram() -> String {
    if cfg!(windows) {
        "powershell.exe".into()
    } else {
        match std::env::var("SHELL")
            .ok()
            .filter(|Shell| !Shell.is_empty())
        {
            Some(Explicit) => Explicit,
            // A login shell may be unspecified in service environments.
            None => "/bin/sh".into(),
        }
    }
}
fn Home() -> String {
    match std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .ok()
        .filter(|Home| !Home.is_empty())
    {
        Some(Explicit) => Explicit,
        // A service account can lack a home directory.
        None => {
            if cfg!(windows) {
                "C:\\".into()
            } else {
                "/".into()
            }
        }
    }
}
fn Native(Size: &PtySize) -> portable_pty::PtySize {
    let mut Dimensions = portable_pty::PtySize::default();
    (Dimensions.rows, Dimensions.cols) = (Size.Rows as u16, Size.Columns as u16);
    Dimensions
}

fn Open(
    Id: &str,
    Program: Option<String>,
    Cwd: Option<String>,
    Size: PtySize,
) -> Result<Arc<Shell>, DeviceFault> {
    let Failed = |Error: String| Fault("Shell.Spawn", Error);
    let Program = match Program {
        Some(Explicit) => Explicit,
        // Only omitted shell options use the account settings.
        None => DefaultProgram(),
    };
    let Cwd = match Cwd {
        Some(Explicit) => Explicit,
        // Only omitted shell options use the account settings.
        None => Home(),
    };
    if !std::path::Path::new(&Cwd).is_dir() {
        return Err(Fault("Workspace.Path", format!("{Cwd} is not a directory")));
    }
    let Pair = NativePtySystem::default()
        .openpty(Native(&Size))
        .map_err(|Error| Failed(Error.to_string()))?;
    let mut Command = portable_pty::CommandBuilder::new(&Program);
    Command.cwd(&Cwd);
    if !cfg!(windows) {
        Command.env("TERM", "xterm-256color");
    }
    let mut Child = Pair
        .slave
        .spawn_command(Command)
        .map_err(|Error| Failed(Error.to_string()))?;
    drop(Pair.slave);
    let mut Reader = Pair
        .master
        .try_clone_reader()
        .map_err(|Error| Failed(Error.to_string()))?;
    let Writer = Pair
        .master
        .take_writer()
        .map_err(|Error| Failed(Error.to_string()))?;
    let Killer = Child.clone_killer();
    let (Changed, _) = watch::channel(0);
    let Opened = Arc::new(Shell {
        Id: Id.into(),
        Program,
        Cwd,
        StartedAt: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        Output: Mutex::new(Output {
            Bytes: VecDeque::new(),
            First: 0,
            State: PtyState::Running,
            ExitCode: None,
            Ended: None,
            Applied: 0,
            Keys: VecDeque::new(),
            Size,
        }),
        Changed,
        Writer: Mutex::new(Writer),
        Master: Mutex::new(Pair.master),
        Killer: Mutex::new(Killer),
    });
    let Reading = Opened.clone();
    std::thread::spawn(move || {
        let mut Buffer = [0u8; 8192];
        // ConPTY asks where the cursor is when it starts and waits for the
        // answer; the device gives it, at the top left, in place of the
        // terminal that has yet to attach.
        let mut Asked = !cfg!(windows);
        loop {
            match Reader.read(&mut Buffer) {
                Ok(0) | Err(_) => break,
                Ok(Count) => {
                    let mut Chunk = &Buffer[..Count];
                    let mut Rest;
                    if !Asked
                        && let Some(At) = Chunk.windows(4).position(|Bytes| Bytes == b"\x1b[6n")
                    {
                        Asked = true;
                        Rest = Chunk[..At].to_vec();
                        Rest.extend_from_slice(&Chunk[At + 4..]);
                        Chunk = &Rest;
                        if let Ok(mut Writer) = Reading.Writer.lock()
                            && let Err(Error) =
                                Writer.write_all(b"\x1b[1;1R").and_then(|()| Writer.flush())
                        {
                            // A missed cursor report must not discard output already read.
                            crate::Diagnostic(format_args!(
                                "Cursor report failed ({})",
                                Error.kind()
                            ));
                        }
                    }
                    let mut Held = Reading.Held();
                    Held.Bytes.extend(Chunk);
                    while Held.Bytes.len() > Retained {
                        let Excess = Held.Bytes.len() - Retained;
                        Held.Bytes.drain(..Excess);
                        Held.First += Excess as u64;
                    }
                    let Next = Held.Next();
                    drop(Held);
                    Reading.Changed.send_replace(Next);
                }
            }
        }
    });
    let Waiting = Opened.clone();
    std::thread::spawn(move || {
        let Status = Child.wait();
        // Output written just before the end arrives first.
        std::thread::sleep(Duration::from_millis(100));
        let mut Held = Waiting.Held();
        if Held.State == PtyState::Running {
            match &Status {
                Ok(Status) => {
                    Held.State = PtyState::Exited;
                    Held.ExitCode = Some(u64::from(Status.exit_code()));
                }
                Err(_) => Held.State = PtyState::Failed,
            }
            Held.Ended = Some(Instant::now());
        }
        let Next = Held.Next();
        drop(Held);
        Waiting.Changed.send_replace(Next);
    });
    Ok(Opened)
}

/// Whether a key was applied already; else remembers it.
fn Fresh(Shell: &Shell, Key: &str) -> bool {
    let mut Held = Shell.Held();
    if Held.Keys.iter().any(|Known| Known == Key) {
        return false;
    }
    Held.Keys.push_back(Key.into());
    if Held.Keys.len() > Keys {
        Held.Keys.pop_front();
    }
    Held.Applied += 1;
    true
}

/// Answers a `Shell` call; `allowed` says whether the operator allows shells.
pub async fn Perform(Call: Option<ToolCall>, Allowed: bool) -> DeviceReply {
    match Operate(Call, Allowed).await {
        Ok(Reply) => Reply,
        Err(Error) => FolderWorkspace::Reply(Err(Error)),
    }
}

async fn Operate(Call: Option<ToolCall>, Allowed: bool) -> Answer {
    let Call = Call.ok_or_else(|| Fault("Request.Invalid", "The call names no shell"))?;
    let Id = Call.Arguments["Shell"]
        .as_str()
        .filter(|Id| !Id.is_empty())
        .ok_or_else(|| Fault("Request.Invalid", "The call names no shell"))?
        .to_owned();
    let Operation: DeviceShellOperation =
        serde_json::from_value(Call.Arguments["Operation"].clone())
            .map_err(|Error| Fault("Request.Invalid", Error.to_string()))?;
    if !Allowed {
        StopAll();
        if !matches!(
            Operation,
            DeviceShellOperation::Read(_) | DeviceShellOperation::List(_)
        ) {
            return Err(Fault(
                "Shell.Disabled",
                "The operator of this device does not allow shells",
            ));
        }
    }
    let Missing = || Fault("Shell.NotFound", "This device holds no such shell");
    match Operation {
        DeviceShellOperation::List(_) => Ok(DeviceReply {
            Preview: None,
            Result: None,
            Fault: None,
            Context: None,
            Running: None,
            Transfer: None,
            Shell: None,
            Shells: Some(DeviceShellList {
                Items: Listed().iter().map(|Shell| Shell.View(None)).collect(),
            }),
        }),
        DeviceShellOperation::Open(Open_) => {
            if let Some(Known) = Find(&Id) {
                return Shown(Known.View(None));
            }
            let Opened = tokio::task::spawn_blocking(move || {
                Open(&Id, Open_.Program, Open_.Cwd, Open_.Size)
            })
            .await
            .map_err(|Error| Fault("Tool.Join", Error.to_string()))??;
            crate::DeviceStateLock(Shells()).insert(Opened.Id.clone(), Opened.clone());
            Shown(Opened.View(None))
        }
        DeviceShellOperation::Read(Read_) => {
            let Shell = Find(&Id).ok_or_else(Missing)?;
            let After: u64 = Read_
                .After
                .parse()
                .map_err(|_| Fault("Pty.Cursor", "The cursor is not a number"))?;
            let (Next, Running) = {
                let Held = Shell.Held();
                (Held.Next(), Held.State == PtyState::Running)
            };
            if After > Next {
                return Err(Fault("Pty.Cursor", "The cursor is beyond the output"));
            }
            if After == Next && Running && Read_.WaitMilliseconds > 0 {
                let mut Changes = Shell.Changed.subscribe();
                let Wait = Duration::from_millis(Read_.WaitMilliseconds.min(2000));
                let _ = tokio::time::timeout(Wait, async {
                    loop {
                        if Changes.changed().await.is_err() {
                            return;
                        }
                        let Held = Shell.Held();
                        if Held.Next() > After || Held.State != PtyState::Running {
                            return;
                        }
                    }
                })
                .await;
            }
            Shown(Shell.View(Some(After)))
        }
        DeviceShellOperation::Input(Input) => {
            let Shell = Find(&Id).ok_or_else(Missing)?;
            if Shell.Held().State != PtyState::Running {
                return Err(Fault("Pty.Ended", "The shell has ended"));
            }
            let Bytes = STANDARD
                .decode(&Input.Data)
                .map_err(|_| Fault("Pty.Request", "The input is not base64"))?;
            if Fresh(&Shell, &Input.Key) {
                let Writing = Shell.clone();
                tokio::task::spawn_blocking(move || {
                    let mut Writer = crate::DeviceStateLock(&Writing.Writer);
                    Writer.write_all(&Bytes).and_then(|()| Writer.flush())
                })
                .await
                .map_err(|Error| Fault("Tool.Join", Error.to_string()))?
                .map_err(|Error| Fault("Pty.Transport", Error.to_string()))?;
            }
            Shown(Shell.View(None))
        }
        DeviceShellOperation::Resize(Resize) => {
            let Shell = Find(&Id).ok_or_else(Missing)?;
            if Fresh(&Shell, &Resize.Key) {
                crate::DeviceStateLock(&Shell.Master)
                    .resize(Native(&Resize.Size))
                    .map_err(|Error| Fault("Pty.Size", Error.to_string()))?;
                Shell.Held().Size = Resize.Size;
            }
            Shown(Shell.View(None))
        }
        DeviceShellOperation::Stop(_) => {
            let Shell = Find(&Id).ok_or_else(Missing)?;
            Shell.Stop();
            Shown(Shell.View(None))
        }
    }
}
