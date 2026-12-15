//! One stdio connection per Host session. A separate context owner lock
//! keeps two sessions from attaching to the same browser during handoff.
mod Tools;
use crate::Interaction::{self, Barrier, Handoff, Observation, Pending, Permit};
use Tools::Call;
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{self, Error, ErrorKind},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    process::{Child, ChildStdout, Command},
    time::{Instant, timeout},
};
use uuid::Uuid;

const Limit: u64 = 262144;
const Life: Duration = Duration::from_secs(120);
const Deadline: Duration = Duration::from_secs(12);

fn Invalid() -> Error {
    Error::new(
        ErrorKind::InvalidData,
        "Invalid browser protocol or configuration",
    )
}
fn Blocked(E: Barrier) -> Error {
    Error::other(format!("{E:?}"))
}

async fn Frame<R: AsyncBufRead + Unpin>(
    Reader: &mut R,
    Bytes: &mut Vec<u8>,
) -> io::Result<Option<Value>> {
    let Remaining = Limit.checked_sub(Bytes.len() as u64).ok_or_else(Invalid)?;
    let Count = Reader.take(Remaining).read_until(b'\n', Bytes).await?;
    if Count == 0 && Bytes.is_empty() {
        return Ok(None);
    }
    if Bytes.last() != Some(&b'\n') {
        return Err(Invalid());
    }
    let Data = serde_json::from_slice(Bytes).map_err(|_| Invalid())?;
    Bytes.clear();
    Ok(Some(Data))
}

fn Encode(Data: Value) -> io::Result<Vec<u8>> {
    let mut Out = serde_json::to_vec(&Data)?;
    if Out.len() as u64 >= Limit {
        return Err(Invalid());
    }
    Out.push(b'\n');
    Ok(Out)
}

struct Context {
    _Owner: File,
    Control: UnixListener,
    Worker: Child,
    Reader: BufReader<ChildStdout>,
    Lease: Option<Permit>,
    Page: Option<(bool, Observation)>,
    Idle: Instant,
}
impl Context {
    fn Start(Base: &Path, Config: &Value) -> io::Result<Self> {
        let Owner = Interaction::Lock(Base, "session").map_err(Blocked)?;
        let Socket = Base.with_extension("sock");
        match std::fs::remove_file(&Socket) {
            Ok(()) => {}
            Err(E) if E.kind() == ErrorKind::NotFound => {}
            Err(E) => return Err(E),
        }
        let Control = UnixListener::bind(Socket)?;
        let mut Worker = Command::new(Config["Node"].as_str().ok_or_else(Invalid)?)
            .args(["-e", include_str!("Browser/Driver.cjs")])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let Reader = BufReader::new(Worker.stdout.take().ok_or_else(Invalid)?);
        Ok(Self {
            _Owner: Owner,
            Control,
            Worker,
            Reader,
            Lease: None,
            Page: None,
            Idle: Instant::now() + Life,
        })
    }
    fn Tick(&mut self, Base: &Path) -> bool {
        let Paused = !matches!(Base.with_extension("hold").try_exists(), Ok(false));
        if self
            .Lease
            .as_ref()
            .is_some_and(|Held| !Held.Valid() || Paused)
        {
            self.Lease = None;
            self.Page = None;
        }
        if Paused {
            self.Idle = Instant::now() + Life;
        }
        !Paused && self.Idle <= Instant::now()
    }
    async fn Exchange(&mut self, Op: Value) -> io::Result<Value> {
        let Input = self.Worker.stdin.as_mut().ok_or_else(Invalid)?;
        Input.write_all(&Encode(Op)?).await?;
        Input.flush().await?;
        Frame(&mut self.Reader, &mut Vec::new())
            .await?
            .ok_or_else(Invalid)
    }
    async fn Perform(
        &mut self,
        Base: &Path,
        Call: Call,
        Human: bool,
        Config: &Value,
    ) -> io::Result<Result<Value, Barrier>> {
        // Operator commands and return are mutually exclusive. For an agent the
        // lease is the drain barrier, so a concurrent pause can immediately fence it.
        let _Guard = if Human {
            let Ok(Guard) = Interaction::Lock(Base, "operator") else {
                return Ok(Err(Barrier::Busy));
            };
            if std::fs::read_to_string(Base.with_extension("hold"))
                .as_deref()
                .ok()
                != Some("Human")
                || Base.with_extension("pending").try_exists()?
                || matches!(Call, Call::Open(_))
            {
                return Ok(Err(Barrier::Protected));
            }
            Some(Guard)
        } else {
            if let Err(E) = Interaction::CheckStop(Base) {
                return Ok(Err(E));
            }
            if self.Lease.is_none() {
                self.Page = None;
                match Permit::Acquire(Base, Life) {
                    Ok(Token) => self.Lease = Some(Token),
                    Err(E) => return Ok(Err(E)),
                }
            }
            None
        };
        let Observe = matches!(Call, Call::Observe(_));
        let View = self
            .Page
            .take()
            .filter(|(Owner, _)| *Owner == Human)
            .map(|(_, Page)| Page);
        let mut Op = match Call.Command(View) {
            Ok(Op) => Op,
            Err(E) => return Ok(Err(E)),
        };
        if Op["action"] == "open" {
            Op["config"] = Config.clone()
        }
        if !Human && !self.Lease.as_ref().is_some_and(Permit::Valid) {
            return Ok(Err(Barrier::Stale));
        }
        self.Idle = Instant::now() + Life;
        if let Some(Held) = &mut self.Lease {
            Held.Until = self.Idle;
        }
        let Pending = if Observe {
            None
        } else {
            Some(Pending::Begin(Base, &Uuid::new_v4().to_string()).map_err(Blocked)?)
        };
        if !Human && Base.with_extension("hold").try_exists()? {
            if let Some(P) = Pending {
                P.Finish().map_err(Blocked)?;
            }
            return Ok(Err(Barrier::Protected));
        }
        // On post-dispatch uncertainty close the transport. Returning an ordinary
        // MCP error would falsely tell the Host that the effect is known.
        let Reply = timeout(Deadline, self.Exchange(Op)).await??;
        match Reply["status"].as_str() {
            Some("view") if Observe => {
                if !Human && Interaction::CheckStop(Base).is_err() {
                    return Ok(Err(Barrier::Protected));
                }
                let (Page, Answer) = Tools::Observe(&Reply).map_err(Blocked)?;
                self.Page = Some((Human, Page));
                Ok(Ok(Answer))
            }
            Some(S @ ("stale" | "done")) => {
                if let Some(P) = Pending {
                    P.Finish().map_err(Blocked)?;
                }
                if S == "stale" {
                    return Ok(Err(Barrier::Stale));
                }
                Ok(Ok(json!({"Applied":true})))
            }
            _ => Err(Invalid()),
        }
    }
}

fn Answer(Result: Result<Value, Barrier>) -> Value {
    let Failed = Result.is_err();
    let Data = Result.unwrap_or_else(|Reason| json!({"Error":format!("Browser.{Reason:?}")}));
    json!({"content":[{"type":"text","text":Data.to_string()}],"isError":Failed})
}

async fn Agent(
    Current: &mut Option<Context>,
    Base: &Path,
    Params: Value,
    Config: &Value,
) -> io::Result<Value> {
    if Current.as_mut().is_some_and(|C| C.Tick(Base)) {
        *Current = None;
    }
    let Ok(Call) = serde_json::from_value::<Call>(Params) else {
        return Ok(Answer(Err(Barrier::Denied)));
    };
    if matches!(Call, Call::Open(_)) {
        if Current.is_some() {
            return Ok(Answer(Err(Barrier::Busy)));
        }
        if let Err(E) = Interaction::CheckStop(Base) {
            return Ok(Answer(Err(E)));
        }
        let Ok(New) = Context::Start(Base, Config) else {
            return Ok(Answer(Err(Barrier::Busy)));
        };
        *Current = Some(New);
    }
    let Some(Session) = Current else {
        return Ok(Answer(Err(Barrier::Stale)));
    };
    Ok(Answer(Session.Perform(Base, Call, false, Config).await?))
}
async fn Serve(Base: &Path, Config: Value) -> io::Result<()> {
    let mut Input = BufReader::new(tokio::io::stdin());
    let mut Output = tokio::io::stdout();
    let mut Current: Option<Context> = None;
    let mut Bytes = Vec::new();
    let mut Tick = tokio::time::interval(Duration::from_millis(100));
    let mut Initialized = false;
    loop {
        let Request = tokio::select! {
            _=Tick.tick()=>{
                if Current.as_mut().is_some_and(|C|C.Tick(Base)){Current=None;}
                continue
            }
            Socket=async{Current.as_ref().unwrap().Control.accept().await},if Current.is_some()=>{
                let (Stream,_)=Socket?;
                let mut Stream=BufReader::new(Stream);
                let Ok(Ok(Some(Data)))=timeout(Duration::from_secs(2),Frame(&mut Stream,&mut Vec::new())).await else{continue};
                let Ok(Call)=serde_json::from_value::<Call>(Data) else{continue};
                let Result=Current.as_mut().unwrap().Perform(Base,Call,true,&Config).await?;
                let _=timeout(Duration::from_secs(2),Stream.get_mut().write_all(&Encode(Answer(Result))?)).await;
                continue
            }
            Read=Frame(&mut Input,&mut Bytes)=>match Read?{Some(R)=>R,None=>return Ok(())},
        };
        if Request["jsonrpc"] != "2.0" {
            return Err(Invalid());
        }
        let Some(Id) = Request.get("id") else {
            continue;
        };
        let mut Response = json!({"id":Id,"jsonrpc":"2.0"});
        match Request["method"].as_str() {
            Some("initialize") if !Initialized => {
                Initialized = true;
                Response["result"] = json!({"protocolVersion":"2025-11-25","serverInfo":{"name":"ArmillaryBrowser","version":env!("CARGO_PKG_VERSION")},"capabilities":{"tools":{}}});
            }
            Some("ping") => Response["result"] = json!({}),
            Some("tools/list") if Initialized => {
                Response["result"] = json!({"tools":Tools::Descriptors()})
            }
            Some("tools/call") if Initialized => {
                Response["result"] =
                    Agent(&mut Current, Base, Request["params"].clone(), &Config).await?
            }
            _ => Response["error"] = json!({"code":-32601,"message":"Unknown method"}),
        }
        Output.write_all(&Encode(Response)?).await?;
        Output.flush().await?;
    }
}
async fn Control(Base: &Path, Action: Handoff) -> io::Result<()> {
    let _Guard = Interaction::Lock(Base, "operator").map_err(Blocked)?;
    Interaction::ChangeLocked(Base, Action, None, || async { Ok::<(), Barrier>(()) })
        .await
        .map_err(Blocked)
}
pub async fn Run(Args: Vec<String>) -> io::Result<()> {
    if Args.len() != 1 && !(Args.len() == 2 && Args[0] == "reconcile") {
        return Err(Invalid());
    }
    if Args[0] == "describe" {
        return tokio::io::stdout()
            .write_all(&Encode(Tools::Descriptors())?)
            .await;
    }
    let mut Bytes = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(File::open("browser.json")?, Limit),
        &mut Bytes,
    )?;
    if Bytes.len() as u64 >= Limit {
        return Err(Invalid());
    }
    let Config: Value = serde_json::from_slice(&Bytes)?;
    if !Config["Node"]
        .as_str()
        .is_some_and(|N| Path::new(N).is_absolute())
        || !Config["Playwright"].is_string()
        || !Config["Chromium"].is_string()
    {
        return Err(Invalid());
    }
    let Offline = Config["Html"].is_string();
    if Offline == Config["StartUrl"].is_string() || (!Offline && !Config["Proxy"].is_string()) {
        return Err(Invalid());
    }
    let State = PathBuf::from(Config["State"].as_str().ok_or_else(Invalid)?);
    let Meta = State.symlink_metadata()?;
    if !State.is_absolute() || !Meta.is_dir() || Meta.permissions().mode() & 0o077 != 0 {
        return Err(Invalid());
    }
    let Base = State.join("browser");
    match Args[0].as_str() {
        "review" | "reconcile" => {
            let _Owner = Interaction::Lock(&Base, "session").map_err(Blocked)?;
            let _Operator = Interaction::Lock(&Base, "operator").map_err(Blocked)?;
            let Path = Base.with_extension("pending");
            let Id = std::fs::read_to_string(&Path)?;
            Uuid::parse_str(&Id).map_err(|_| Invalid())?;
            if Args[0] == "review" {
                return tokio::io::stdout()
                    .write_all(&Encode(json!({"Pending":Id}))?)
                    .await;
            }
            if Args[1] != Id {
                return Err(Invalid());
            }
            std::fs::remove_file(Path)?;
            crate::Durable::SyncDirectory(&State)
        }
        "serve" => Serve(&Base, Config).await,
        "pause" => Control(&Base, Handoff::Pause).await,
        "takeover" => Control(&Base, Handoff::Takeover).await,
        "return" => Control(&Base, Handoff::Return).await,
        "human" => {
            let mut Socket =
                BufReader::new(UnixStream::connect(Base.with_extension("sock")).await?);
            let Request = Frame(&mut BufReader::new(tokio::io::stdin()), &mut Vec::new())
                .await?
                .ok_or_else(Invalid)?;
            Socket.get_mut().write_all(&Encode(Request)?).await?;
            let Reply = Frame(&mut Socket, &mut Vec::new())
                .await?
                .ok_or_else(Invalid)?;
            tokio::io::stdout().write_all(&Encode(Reply)?).await
        }
        _ => Err(Invalid()),
    }
}
