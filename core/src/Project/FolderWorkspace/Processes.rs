//! Commands that `Exec` started in the background, and `Process`, which reads
//! their new output, writes to their input and stops them. The table lives in
//! the device process; `processes.json` in the state directory lists it for
//! the terminal, which asks for stops through `processes-stop.json`.
use super::{Answer, Fault, Outcome};
use crate::Platform::Shell::Tree;
use ArmillaryProtocol::{ToolCall, ToolResult};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

/// The output a process keeps that nobody has read yet; older output is dropped.
const KeptBytes: usize = 1024 * 1024;
/// The output one answer returns at most.
const AnswerBytes: usize = 64 * 1024;
/// Ended processes the table keeps for a last read.
const EndedKept: usize = 32;
/// How long output must pause before an answer returns it.
const Quiet: Duration = Duration::from_millis(300);

struct Process {
    Folder: String,
    Command: String,
    Pid: u32,
    StartedAt: String,
    Output: Vec<u8>,
    Dropped: bool,
    ExitCode: Option<i64>,
    Signal: Option<u64>,
    Ended: bool,
    Input: Option<tokio::process::ChildStdin>,
    Tree: Option<Tree>,
    Last: Instant,
}

type Table = Mutex<BTreeMap<String, Process>>;
fn Processes() -> &'static Table {
    static Processes: OnceLock<Table> = OnceLock::new();
    Processes.get_or_init(Table::default)
}
fn Lock() -> std::sync::MutexGuard<'static, BTreeMap<String, Process>> {
    Processes()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Starts watching a spawned command; it keeps running after the call.
pub(super) fn Adopt(
    Folder: &str,
    Command: &str,
    mut Child: tokio::process::Child,
    TimeoutSeconds: u64,
) -> Outcome<String> {
    let Id = format!(
        "p{}",
        &ArmillaryKernel::HashBytes(uuid::Uuid::new_v4().as_bytes())[..8]
    );
    let Tree = Tree::Of(&Child).map_err(|Error| Fault("Exec.Spawn", Error.to_string()))?;
    let Pid = Child
        .id()
        .ok_or_else(|| Fault("Exec.Spawn", "The command ended before it was started"))?;
    let (Out, ErrorOutput, Input) = (Child.stdout.take(), Child.stderr.take(), Child.stdin.take());
    {
        let mut Table = Lock();
        // The table keeps the newest ended processes.
        let Ended: Vec<String> = Table
            .iter()
            .filter(|(_, Process)| Process.Ended)
            .map(|(Id, _)| Id.clone())
            .collect();
        for Old in Ended.iter().take(Ended.len().saturating_sub(EndedKept)) {
            Table.remove(Old);
        }
        Table.insert(
            Id.clone(),
            Process {
                Folder: Folder.into(),
                Command: Command.into(),
                Pid,
                StartedAt: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                Output: Vec::new(),
                Dropped: false,
                ExitCode: None,
                Signal: None,
                Ended: false,
                Input,
                Tree: Some(Tree),
                Last: Instant::now(),
            },
        );
    }
    for Stream in [
        Out.map(|Stream| Box::new(Stream) as Box<dyn AsyncRead + Unpin + Send>),
        ErrorOutput.map(|Stream| Box::new(Stream) as Box<dyn AsyncRead + Unpin + Send>),
    ]
    .into_iter()
    .flatten()
    {
        tokio::spawn(Collect(Id.clone(), Stream));
    }
    let Watched = Id.clone();
    tokio::spawn(async move {
        let Status = tokio::select! {
            Status = Child.wait() => Status.ok(),
            _ = tokio::time::sleep(Duration::from_secs(TimeoutSeconds)) => None,
        };
        let mut Table = Lock();
        if let Some(Process) = Table.get_mut(&Watched) {
            match Status {
                // The leader has ended by itself; its group is left alone.
                Some(Status) => {
                    if let Some(Tree) = Process.Tree.as_mut() {
                        Tree.Release();
                    }
                    Process.ExitCode = Status.code().map(i64::from);
                    Process.Signal = crate::Platform::Shell::SignalOf(&Status);
                }
                None => Process.ExitCode = None,
            }
            Process.Tree = None;
            Process.Input = None;
            Process.Ended = true;
        }
        drop(Table);
        Publish();
    });
    Publish();
    Ok(Id)
}

async fn Collect(Id: String, mut Stream: Box<dyn AsyncRead + Unpin + Send>) {
    let mut Buffer = [0; 8192];
    while let Ok(Size @ 1..) = Stream.read(&mut Buffer).await {
        let mut Table = Lock();
        let Some(Process) = Table.get_mut(&Id) else {
            return;
        };
        Process.Output.extend_from_slice(&Buffer[..Size]);
        if Process.Output.len() > KeptBytes {
            let Excess = Process.Output.len() - KeptBytes;
            Process.Output.drain(..Excess);
            Process.Dropped = true;
        }
        Process.Last = Instant::now();
    }
}

/// Waits up to `wait` for the process to end or for its output to pause,
/// then returns what it wrote since the last answer.
pub(super) async fn Read(Id: &str, Wait: Duration) -> Outcome<Value> {
    let Started = Instant::now();
    loop {
        {
            let Table = Lock();
            let Process = Table.get(Id).ok_or_else(|| Missing(Id))?;
            let Paused = !Process.Output.is_empty() && Process.Last.elapsed() >= Quiet;
            if Process.Ended || Paused || Started.elapsed() >= Wait {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let mut Table = Lock();
    let Process = Table.get_mut(Id).ok_or_else(|| Missing(Id))?;
    let Taken = Process.Output.len().min(AnswerBytes);
    let Bytes: Vec<u8> = Process.Output.drain(..Taken).collect();
    let mut Answer = json!({
        "Process": Id,
        "Running": !Process.Ended,
        "Output": String::from_utf8_lossy(&Bytes),
    });
    if Process.Ended {
        Answer["ExitCode"] = json!(Process.ExitCode);
        if let Some(Signal) = Process.Signal {
            Answer["Signal"] = json!(Signal);
        }
    }
    if !Process.Output.is_empty() {
        Answer["MoreOutput"] = json!(true);
    }
    if std::mem::take(&mut Process.Dropped) {
        Answer["OutputDropped"] = json!(true);
    }
    Ok(Answer)
}

fn Missing(Id: &str) -> ArmillaryProtocol::DeviceFault {
    Fault(
        "Process.NotFound",
        format!("No background process {Id} runs on this device"),
    )
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ProcessArguments {
    Process: String,
    Input: Option<String>,
    #[serde(default)]
    Stop: bool,
    WaitSeconds: Option<u64>,
}

/// `Process`: new output, input and stop of a background command.
pub(super) async fn Call(Call: &ToolCall) -> Outcome<ToolResult> {
    let Asked: ProcessArguments = super::Arguments(Call)?;
    if Asked.Stop {
        Stop(&Asked.Process)?;
    } else if let Some(Text) = &Asked.Input {
        let Input = {
            let mut Table = Lock();
            let Process = Table
                .get_mut(&Asked.Process)
                .ok_or_else(|| Missing(&Asked.Process))?;
            Process.Input.take()
        };
        let Some(mut Input) = Input else {
            return Err(Fault(
                "Process.Input",
                "The process has ended or its input is closed",
            ));
        };
        let Written = async {
            Input.write_all(Text.as_bytes()).await?;
            Input.flush().await
        }
        .await;
        if let Some(Process) = Lock().get_mut(&Asked.Process) {
            Process.Input = Some(Input);
        }
        Written.map_err(|Error| Fault("Process.Input", Error.to_string()))?;
    }
    let Default = if Asked.Input.is_some() || Asked.Stop {
        2
    } else {
        5
    };
    let Wait = Duration::from_secs(match Asked.WaitSeconds {
        Some(Seconds) => Seconds.min(60),
        None => Default,
    });
    Ok(Answer(Call, Read(&Asked.Process, Wait).await?))
}

/// Stops a process and the processes it started.
pub(super) fn Stop(Id: &str) -> Outcome<()> {
    let mut Table = Lock();
    let Process = Table.get_mut(Id).ok_or_else(|| Missing(Id))?;
    // Dropping the tree stops the process group.
    Process.Tree = None;
    Process.Input = None;
    Ok(())
}

/// Writes the table for the terminal's `/ps`.
fn Publish() {
    let Listed: Vec<Value> = Lock()
        .iter()
        .map(|(Id, Process)| {
            json!({"Id":Id,"Folder":Process.Folder,"Command":Process.Command,"Pid":Process.Pid,
                "StartedAt":Process.StartedAt,"Running":!Process.Ended,"ExitCode":Process.ExitCode})
        })
        .collect();
    let Ok(Home) = crate::Platform::Profile::StateHome() else {
        return;
    };
    let Written = std::fs::create_dir_all(&Home).and_then(|()| {
        let Staged = Home.join("processes.json.tmp");
        std::fs::write(
            &Staged,
            serde_json::to_vec(&json!({ "Processes": Listed })).expect("JSON"),
        )?;
        std::fs::rename(Staged, Home.join("processes.json"))
    });
    if Written.is_err() {
        crate::Diagnostic(format_args!("Background process list could not be written"));
    }
}

/// Carries out the stops the terminal asked for; the device runs it once a second.
pub fn ServeStops() {
    let Ok(Home) = crate::Platform::Profile::StateHome() else {
        return;
    };
    let Path = Home.join("processes-stop.json");
    let Ok(Bytes) = std::fs::read(&Path) else {
        return;
    };
    if std::fs::remove_file(&Path).is_err() {
        return;
    }
    #[derive(serde::Deserialize)]
    struct Stops {
        Stop: Vec<String>,
    }
    let Asked: Stops = match serde_json::from_slice(&Bytes) {
        Ok(Asked) => Asked,
        Err(Error) => {
            crate::Diagnostic(format_args!(
                "Background stop request is malformed: {Error}"
            ));
            return;
        }
    };
    for Id in &Asked.Stop {
        Stop(Id).ok();
    }
}

/// Starts the loop that carries out the terminal's stop requests.
pub fn Watch() {
    static Started: OnceLock<()> = OnceLock::new();
    Started.get_or_init(|| {
        tokio::spawn(async {
            let mut Tick = tokio::time::interval(Duration::from_secs(1));
            loop {
                Tick.tick().await;
                ServeStops();
            }
        });
    });
}
