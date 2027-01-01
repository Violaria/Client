use crate::{Output, Request};
use std::{io, sync::mpsc};

// The owner has no event-loop dependency on the node. An EOF, a timeout,
// malformed commands and missing acknowledgements all drop the same session.
pub fn Serve(
    Device: &mut dyn Output,
    Rx: mpsc::Receiver<Vec<u8>>,
    Timeout: std::time::Duration,
    Ack: impl Fn() -> io::Result<()>,
) -> io::Result<()> {
    let Next = || {
        Rx.recv_timeout(Timeout).map_err(|E| match E {
            mpsc::RecvTimeoutError::Timeout => io::ErrorKind::TimedOut,
            mpsc::RecvTimeoutError::Disconnected => io::ErrorKind::UnexpectedEof,
        })
    };
    Ack()?;
    loop {
        let Line = Next()?;
        match serde_json::from_slice::<Request>(&Line)? {
            Request::Heartbeat => Device.Heartbeat()?,
            Request::Send(Report) => Device.Send(Report)?,
            Request::Release => Device.Release()?,
            Request::Close => {
                Device.Close()?;
                return Ack();
            }
        }
        Ack()?;
    }
}
