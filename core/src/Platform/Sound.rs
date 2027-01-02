//! What a picture source plays, recorded by a program the system brings for
//! that. One recording per source, taken piece by piece.
use crate::Screens::Missing;
use std::{collections::BTreeMap, io, process::Stdio, time::Duration};
use tokio::{
    io::AsyncReadExt,
    process::{Child, Command},
    sync::{Mutex, mpsc, oneshot},
    task::JoinHandle,
    time::{Instant, sleep_until},
};

/// One second of 48 kHz stereo in 16 bits.
pub(crate) const Second: usize = 48_000 * 4;
/// A recording nobody continues for this long ends.
const Idle: Duration = Duration::from_secs(5);

/// How much is wanted, and who waits for it.
type Piece = (usize, oneshot::Sender<Vec<u8>>);
struct Recording {
    Id: String,
    Pieces: mpsc::Sender<Piece>,
    Worker: JoinHandle<()>,
}
pub(crate) struct Recorder(Mutex<BTreeMap<String, Recording>>);

impl Recorder {
    pub(crate) const fn New() -> Self {
        Self(Mutex::const_new(BTreeMap::new()))
    }
    /// Begins a recording with the first of the programs that is installed.
    pub(crate) async fn Begin(
        &self,
        Source: &str,
        Programs: Vec<Command>,
    ) -> Result<String, Missing> {
        let mut Recordings = self.0.lock().await;
        // The sound card takes one reader at a time.
        if let Some(Prior) = Recordings.remove(Source) {
            drop(Prior.Pieces);
            Prior.Worker.await.map_err(|_| Missing::Sound)?;
        }
        let Running = Programs
            .into_iter()
            .find_map(|Program| match Start(Program) {
                Err(Error) if Error.kind() == io::ErrorKind::NotFound => None,
                Started => Some(Started),
            })
            .ok_or(Missing::Sound)?
            .map_err(|_| Missing::Sound)?;
        let Id = uuid::Uuid::new_v4().to_string();
        let (Pieces, Asked) = mpsc::channel(1);
        let Worker = tokio::spawn(Keep(Running, Asked));
        let Recording = Recording {
            Id: Id.clone(),
            Pieces,
            Worker,
        };
        Recordings.insert(Source.to_owned(), Recording);
        Ok(Id)
    }
    /// The next piece of a recording.
    pub(crate) async fn Next(
        &self,
        Source: &str,
        Id: &str,
        Bytes: usize,
    ) -> Result<Vec<u8>, Missing> {
        let Pieces = self
            .0
            .lock()
            .await
            .get(Source)
            .filter(|Recording| Recording.Id == Id)
            .map(|Recording| Recording.Pieces.clone())
            .ok_or(Missing::Sound)?;
        let (Answer, Piece) = oneshot::channel();
        let Asked = Pieces.send((Bytes, Answer)).await;
        Asked.map_err(|_| Missing::Sound)?;
        Piece.await.map_err(|_| Missing::Sound)
    }
}
fn Start(mut Program: Command) -> io::Result<Child> {
    Program
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
}
async fn Keep(mut Running: Child, Asked: mpsc::Receiver<Piece>) {
    if let Err(Error) = Hold(&mut Running, Asked).await {
        crate::Diagnostic(format_args!("Recording stopped ({:?})", Error.kind()));
    }
    // The sound card is free only once the program is gone.
    if let Err(Error) = Running.kill().await {
        crate::Diagnostic(format_args!("Recorder left running ({:?})", Error.kind()));
    }
}
/// The first samples. Some versions of the recorder of PipeWire describe the
/// recording before it, with the length of the description in second place.
async fn Opening(Pipe: &mut (impl AsyncReadExt + Unpin)) -> io::Result<Vec<u8>> {
    let mut First = [0; 8];
    Pipe.read_exact(&mut First).await?;
    let [b'd', b'n', b's', b'.', Length @ ..] = First else {
        return Ok(First.into());
    };
    let Rest = u32::from_le_bytes(Length).saturating_sub(8).min(4096);
    Pipe.read_exact(&mut vec![0; Rest as usize]).await?;
    Ok(vec![])
}
/// Reads on between two pieces, so that one follows the other without a gap.
async fn Hold(Running: &mut Child, mut Asked: mpsc::Receiver<Piece>) -> io::Result<()> {
    let mut Pipe = Running.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
    let mut Held = tokio::time::timeout(Idle, Opening(&mut Pipe)).await??;
    let mut Chunk = vec![0; 16 * 1024];
    let mut Wanted: Option<Piece> = None;
    let mut Last = Instant::now();
    loop {
        if let Some((Bytes, Answer)) = Wanted.take_if(|(Bytes, _)| Held.len() >= *Bytes) {
            let Rest = Held.split_off(Bytes);
            // A caller that left does not continue the recording either.
            drop(Answer.send(std::mem::replace(&mut Held, Rest)));
            Last = Instant::now();
        }
        tokio::select! {
            Read = Pipe.read(&mut Chunk) => match Read? {
                0 => return Err(io::ErrorKind::UnexpectedEof.into()),
                Count => Held.extend_from_slice(&Chunk[..Count]),
            },
            Next = Asked.recv(), if Wanted.is_none() => match Next {
                Some(Piece) => Wanted = Some(Piece),
                None => return Ok(()),
            },
            () = sleep_until(Last + Idle), if Wanted.is_none() => return Ok(()),
        }
    }
}

#[cfg(all(test, unix))]
mod Tests {
    use super::*;

    fn Shell(Script: &str) -> Command {
        let mut Program = Command::new("sh");
        Program.args(["-c", Script]);
        Program
    }

    #[tokio::test]
    async fn PiecesFollowEachOtherAndANewRecordingEndsTheLast() {
        let Card = Recorder::New();
        let Programs = || {
            let Counting = "while :; do printf 'abcdefgh'; sleep 0.01; done";
            vec![Command::new("no-such-recorder"), Shell(Counting)]
        };
        let First = Card.Begin("card", Programs()).await.unwrap();
        assert_eq!(
            Card.Next("card", &First, 12).await.unwrap(),
            b"abcdefghabcd"
        );
        assert_eq!(Card.Next("card", &First, 8).await.unwrap(), b"efghabcd");
        let Later = Card.Begin("card", Programs()).await.unwrap();
        assert!(Card.Next("card", &First, 4).await.is_err());
        assert_eq!(Card.Next("card", &Later, 4).await.unwrap(), b"abcd");
        // A description of the recording is not a part of it.
        let Described = Shell("printf 'dns.\\014\\0\\0\\0infoabcdefgh'; sleep 1");
        let Plain = Card.Begin("card", vec![Described]).await.unwrap();
        assert_eq!(Card.Next("card", &Plain, 8).await.unwrap(), b"abcdefgh");
        // Without a program, or with one that fails, nothing is heard.
        let Absent = vec![Command::new("no-such-recorder")];
        assert_eq!(Card.Begin("other", Absent).await, Err(Missing::Sound));
        let Busy = Card.Begin("other", vec![Shell("exit 1")]).await.unwrap();
        assert_eq!(Card.Next("other", &Busy, 4).await, Err(Missing::Sound));
    }
}
