use crate::{Output, Request};
use std::{
    io::{self, BufRead, Read, Write},
    sync::mpsc,
};

fn ReadLine() -> io::Result<Vec<u8>> {
    let mut Data = Vec::new();
    io::stdin()
        .lock()
        .take(crate::Maximum)
        .read_until(b'\n', &mut Data)?;
    if Data.last() != Some(&b'\n') {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(Data)
}
/// The requests of the node, until it closes its end.
pub fn Requests() -> mpsc::Receiver<Vec<u8>> {
    let (Tx, Rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        while let Ok(Data) = ReadLine() {
            if Tx.send(Data).is_err() {
                break;
            }
        }
    });
    Rx
}
/// What the node reads after each request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Done,
    /// The computer shows something only the person there may operate. The
    /// request had no effect and the session goes on.
    Refused,
}
pub const Done: &[u8; 3] = b"OK\n";
pub const Refused: &[u8; 3] = b"NO\n";
pub fn Reply(Answer: Answer) -> io::Result<()> {
    let mut Out = io::stdout().lock();
    Out.write_all(match Answer {
        Answer::Done => Done,
        Answer::Refused => Refused,
    })?;
    Out.flush()
}

// The owner has no event-loop dependency on the node. An EOF, a timeout,
// malformed commands and missing acknowledgements all drop the same session.
pub fn Serve(
    Device: &mut dyn Output,
    Rx: mpsc::Receiver<Vec<u8>>,
    Timeout: std::time::Duration,
    Reply: impl Fn(Answer) -> io::Result<()>,
) -> io::Result<()> {
    let Next = || {
        Rx.recv_timeout(Timeout).map_err(|E| match E {
            mpsc::RecvTimeoutError::Timeout => io::ErrorKind::TimedOut,
            mpsc::RecvTimeoutError::Disconnected => io::ErrorKind::UnexpectedEof,
        })
    };
    Reply(Answer::Done)?;
    loop {
        let Line = Next()?;
        match serde_json::from_slice::<Request>(&Line)? {
            Request::Heartbeat => Device.Heartbeat()?,
            Request::Send(Report) => match Device.Send(Report) {
                Err(Cause) if Cause.kind() == io::ErrorKind::PermissionDenied => {
                    Reply(Answer::Refused)?;
                    continue;
                }
                Sent => Sent?,
            },
            Request::Release => Device.Release()?,
            Request::Close => {
                Device.Close()?;
                return Reply(Answer::Done);
            }
        }
        Reply(Answer::Done)?;
    }
}
