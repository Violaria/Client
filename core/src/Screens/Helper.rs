//! The private pipe to the input helper. The helper owns the receiver and
//! releases every key and button by itself once this end goes quiet.
use super::{Missing, Node, Ownership, Playback};
use ArmillaryHid::{Contact, Report, Request, Service};
use futures_util::future::BoxFuture;
use serde::Serialize;
use std::{process::Stdio, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::{mpsc, oneshot},
    time::timeout,
};

type Result<T> = std::result::Result<T, Missing>;
pub(crate) const Startup: Duration = Duration::from_secs(3);

pub(crate) struct Pipe {
    pub(crate) Child: Child,
    pub(crate) Writer: ChildStdin,
    pub(crate) Reader: ChildStdout,
    pub(crate) Watchdog: Duration,
    pub(crate) Reply: Duration,
}
/// The program that owns a USB or serial receiver. Without a watchdog it only
/// confirms the receiver and exits.
pub(crate) fn Receiver(Watchdog: Option<Duration>) -> Command {
    let mut Command = Command::new("ArmillaryHid");
    match Watchdog {
        Some(Limit) => Command
            .arg("--supervise")
            .arg(Limit.as_millis().to_string()),
        None => Command.arg("--probe"),
    };
    Command
}
impl Pipe {
    pub(crate) async fn Open(
        mut Program: Command,
        Target: &impl Serialize,
        Watchdog: Option<Duration>,
        Reply: Duration,
    ) -> Result<Self> {
        let mut Child = Program
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| Missing::Input)?;
        let Writer = Child.stdin.take().ok_or(Missing::Input)?;
        let Reader = Child.stdout.take().ok_or(Missing::Input)?;
        let mut Pipe = Self {
            Child,
            Writer,
            Reader,
            Watchdog: Watchdog.map_or(ArmillaryHid::Reset, |Limit| Limit),
            Reply,
        };
        Pipe.Exchange(Target, Startup).await?;
        Ok(Pipe)
    }
    pub(crate) async fn Exchange(&mut self, R: &impl Serialize, Limit: Duration) -> Result<()> {
        let mut Bytes = serde_json::to_vec(R).map_err(|_| Missing::Input)?;
        Bytes.push(b'\n');
        let Work = async {
            self.Writer
                .write_all(&Bytes)
                .await
                .map_err(|_| Missing::Input)?;
            let mut Ack = [0; 3];
            self.Reader
                .read_exact(&mut Ack)
                .await
                .map_err(|_| Missing::Input)?;
            match &Ack {
                Service::Done => Ok(()),
                Service::Refused => Err(Missing::Protected),
                _ => Err(Missing::Input),
            }
        };
        timeout(Limit, Work).await.map_err(|_| Missing::Input)?
    }
    pub(crate) async fn Close(mut self) -> Result<()> {
        self.Exchange(&Request::Close, Startup).await?;
        self.Wait().await
    }
    pub(crate) async fn Wait(mut self) -> Result<()> {
        drop(self.Writer);
        if timeout(Startup, self.Child.wait())
            .await
            .is_ok_and(|Exit| Exit.is_ok_and(|E| E.success()))
        {
            Ok(())
        } else {
            Err(Missing::Input)
        }
    }
}
/// A request and where its outcome goes.
pub(crate) type Order = (Request, oneshot::Sender<Result<()>>);
/// The live end of an opened receiver. It keeps the helper's watchdog fed and
/// gives up the receiver, releasing everything, as soon as it is stopped.
pub(crate) struct Owner {
    pub(crate) Reply: Duration,
    pub(crate) Queue: mpsc::Sender<Order>,
}
impl Owner {
    pub(crate) async fn Run(
        mut Pipe: Pipe,
        Ownership: &Ownership,
        mut Queue: mpsc::Receiver<Order>,
    ) -> Result<()> {
        let Stop = Ownership.Stopped();
        tokio::pin!(Stop);
        let mut Heartbeat = tokio::time::interval(Pipe.Watchdog / 4);
        loop {
            tokio::select! {
                biased;
                _=&mut Stop=>break,
                _=Heartbeat.tick()=>Pipe.Exchange(&Request::Heartbeat, Pipe.Reply).await?,
                Event=Queue.recv()=>match Event {
                Some((Event, Reply)) => {
                    if Reply.is_closed() {
                        break;
                    }
                    // A refused request had no effect, and the receiver goes on.
                    let Sent = match Pipe.Exchange(&Event, Pipe.Reply).await {
                        Err(Cause) if Cause != Missing::Protected => return Err(Cause),
                        Sent => Sent,
                    };
                    if Reply.send(Sent).is_err() {
                        break;
                    }
                }
                None => break,
                }
            }
        }
        Queue.close();
        Pipe.Close().await
    }
    pub(crate) async fn Send(&self, Event: Request) -> Result<()> {
        let (Reply, Wait) = oneshot::channel();
        self.Queue
            .try_send((Event, Reply))
            .map_err(|_| Missing::Input)?;
        timeout(self.Reply, Wait)
            .await
            .map_err(|_| Missing::Input)?
            .map_err(|_| Missing::Input)?
    }
}
/// A pointer held for a measurement, by the largest coordinate it takes.
pub(crate) struct Held(pub(crate) Pipe, pub(crate) u32);
impl Node::Pointer for Held {
    fn Range(&self) -> u32 {
        self.1
    }
    fn Move(&mut self, X: u32, Y: u32) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            let Axis = |Value: u32| u16::try_from(Value).map_err(|_| Missing::Pointer);
            let Report = Report::AbsolutePointer {
                Buttons: 0,
                Position: Contact {
                    X: Axis(X)?,
                    Y: Axis(Y)?,
                },
                Wheel: 0,
            };
            let Reply = self.0.Reply;
            self.0.Exchange(&Request::Send(Report), Reply).await
        })
    }
    fn Shift(&mut self, X: i16, Y: i16) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            let Report = Report::Pointer {
                Buttons: 0,
                X,
                Y,
                Wheel: 0,
            };
            let Reply = self.0.Reply;
            self.0.Exchange(&Request::Send(Report), Reply).await
        })
    }
    fn Close(self: Box<Self>) -> BoxFuture<'static, Result<()>> {
        Box::pin(self.0.Close())
    }
}
impl Playback::Output<Report> for Owner {
    fn Send<'a>(&'a self, Value: Option<&'a Report>) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.Send(match Value {
                Some(Report) => Request::Send(*Report),
                None => Request::Release,
            })
            .await
        })
    }
    fn Stopped(&self) -> BoxFuture<'_, ()> {
        Box::pin(self.Queue.closed())
    }
    fn Abort(&self) {
        let (Tx, Rx) = oneshot::channel();
        // A cancelled reply forces the owner to close and unregister.
        drop(Rx);
        drop(self.Queue.try_send((Request::Release, Tx)));
    }
}
