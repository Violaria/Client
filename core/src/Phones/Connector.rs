//! A private socket accepts a single Host. No device enrollment, operator
//! credential, machine survey or generic command dispatcher is involved.
use super::*;
use ArmillaryProtocol::Mobile::*;
use futures_util::{StreamExt, stream::FuturesUnordered};

use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    sync::oneshot,
    time::{interval, timeout},
};

#[cfg(unix)]
pub async fn Serve(Node: &str, Socket: &Path) -> Result<()> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
    use tokio::net::{UnixListener, UnixStream};
    if !Node
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        || Node.len() > 64
        || !Node
            .bytes()
            .all(|B| B.is_ascii_alphanumeric() || b"-_".contains(&B))
        || !Socket.is_absolute()
    {
        return Err(Invalid());
    }
    let Uid = rustix::process::geteuid().as_raw();
    let Parent = std::fs::metadata(Socket.parent().ok_or_else(Invalid)?).map_err(FileError)?;
    if !Parent.is_dir() || Parent.uid() != Uid || Parent.mode() & 0o077 != 0 {
        return Err(Invalid());
    }
    let State = StateHome()?;
    std::fs::create_dir_all(&State).map_err(FileError)?;
    let Lock = std::fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(State.join("Mobile.lock"))
        .map_err(FileError)?;
    Lock.try_lock().map_err(FileError)?;
    if let Ok(Old) = std::fs::symlink_metadata(Socket) {
        if !Old.file_type().is_socket()
            || Old.uid() != Uid
            || !matches!(UnixStream::connect(Socket).await,Err(E) if E.kind()==std::io::ErrorKind::ConnectionRefused)
        {
            return Err(Invalid());
        }
        std::fs::remove_file(Socket).map_err(FileError)?;
    }
    let Listener = UnixListener::bind(Socket).map_err(FileError)?;
    std::fs::set_permissions(Socket, std::fs::Permissions::from_mode(0o600)).map_err(FileError)?;
    let Connections = async {
        loop {
            let (Stream, _) = Listener.accept().await.map_err(FileError)?;
            if Stream.peer_cred().is_ok_and(|Peer| Peer.uid() == Uid) {
                // End all live claims with the stream. A new stream gets new connection ids.
                ServeStream(Stream, &State, Node).await?;
            }
        }
    };
    #[cfg(target_os = "linux")]
    tokio::select! {
        biased;
        Result=crate::Screens::Emergency::Monitor(&State)=>Result.map_err(FileError),
        Result=Connections=>Result,
    }
    #[cfg(not(target_os = "linux"))]
    Connections.await
}

async fn Inventory(State: &Path, Node: &str, Tracker: &Connections) -> Result<Event> {
    let Home = State.to_owned();
    let Bindings =
        tokio::task::spawn_blocking(move || WithProfile(&Home, |P| (P.Phones.clone(), false)))
            .await
            .map_err(FileError)??;
    Ok(Event::Inventory {
        Node: Node.into(),
        // A node without bindings reports an empty inventory.
        Reports: Reports(State, ForNode(&Bindings, Some(Node)), Tracker)
            .await?
            .unwrap_or_default(),
    })
}

async fn Perform(
    State: &Path,
    Node: &str,
    Tracker: &Connections,
    Ledger: &Ledger,
    Sequence: u64,
    Request: Request,
    Cancel: oneshot::Receiver<()>,
) -> (u64, Option<Event>) {
    let Work = async {
        match Request {
            Request::Call(Call) => Control::Dispatch(State, Ledger, Node, Tracker, Call).await,
            Request::Recall(Id) => Ledger.Recall(&Id),
        }
    };
    tokio::select! {biased;
        _=Cancel=>(Sequence,None),
        Reply=Work=>(Sequence,Some(Event::Reply{Sequence, Answer:Answer{Result:Reply.Result,Fault:Reply.Fault}}))
    }
}

/// Run a single authenticated connection. The local listener owns access control.
pub async fn ServeStream(
    Stream: impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    State: &Path,
    Node: &str,
) -> Result<()> {
    let Ledger = Ledger::Open(State).map_err(FileError)?;
    let Tracker = Connections::default();
    let (Read, mut Write) = tokio::io::split(Stream);
    let mut Reader = BufReader::new(Read);
    let mut Beat = interval(Duration::from_secs(HeartbeatSeconds));
    let mut Frame = Vec::new();
    let mut Running = FuturesUnordered::new();
    let mut Stops = HashMap::new();
    let mut Last = 0;
    loop {
        let mut Input = (&mut Reader).take(MaxFrame - Frame.len() as u64);
        let Event = tokio::select! {
            Count=Input.read_until(b'\n',&mut Frame)=>{
                if Count.map_err(FileError)?==0 { return Ok(()); }
                let Command=Decode(&Frame).map_err(FileError)?;
                Frame.clear();
                match Command {
                    Command::Dispatch{Sequence,Request}=>{
                        if Sequence<=Last || Running.len()>=Capacity {return Err(Invalid());}
                        Last=Sequence;
                        let (Stop,Cancel)=oneshot::channel();
                        Stops.insert(Sequence,Stop);
                        Running.push(Perform(State,Node,&Tracker,&Ledger,Sequence,Request,Cancel));
                    }
                    Command::Cancel{Sequence}=>{Stops.remove(&Sequence);}
                }
                continue;
            },
            Some((Sequence,Reply))=Running.next(), if !Running.is_empty()=>{
                Stops.remove(&Sequence);
                let Some(Event)=Reply else {continue};
                Event
            },
            _=Beat.tick()=>Inventory(State,Node,&Tracker).await?,
            _=Tracker.Changed.notified()=>Inventory(State,Node,&Tracker).await?,
        };
        timeout(
            Duration::from_secs(HeartbeatSeconds),
            Write.write_all(&Encode(&Event).map_err(FileError)?),
        )
        .await
        .map_err(FileError)?
        .map_err(FileError)?;
    }
}
