//! A guest has no network path to the Host. These local character devices
//! carry the same authenticated TLS streams as the dedicated endpoint.
use super::*;
use ArmillaryProtocol::{
    DevicePairingIssue, DevicePairingIssued, LimitDeviceReplyBytes, ValidateDocument,
};
use rustix::fs::{OFlags, major, minor};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
    pin::Pin,
    task::{Context, Poll, ready},
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, ReadBuf};

pub enum Port {
    Calls,
    Requests,
}

/// The approved profile supplies the public pin and Host identity. Its
/// address is used for TLS verification only, never as a fallback route.
pub async fn Connect(
    Profile: &DeviceEndpointProfile,
    Port: Port,
    Timeout: Duration,
) -> Result<Connection> {
    if Profile.Address.Carrier != DeviceCarrier::Tcp || Profile.Trust.SpkiSha256.is_none() {
        return Err(Failure::Profile);
    }
    let Config = Certificate::Configuration(Profile)?;
    let Name = match Port {
        Port::Calls => "armillary.calls",
        Port::Requests => "armillary.requests",
    };
    tokio::time::timeout(Timeout, async {
        Connection::Handshake(Profile, Config, Open(Name)?).await
    })
    .await
    .map_err(|_| Failure::Timeout)?
}

pub async fn ReceivePairing(
    Profile: &DeviceEndpointProfile,
    Target: &DevicePairingIssue,
    Timeout: Duration,
) -> Result<DevicePairingIssued> {
    if Profile.Address.Carrier != DeviceCarrier::Tcp || Profile.Trust.SpkiSha256.is_none() {
        return Err(Failure::Profile);
    }
    Profile.Validate().map_err(|_| Failure::Profile)?;
    ValidateDocument("DevicePairingIssue", &serde_json::json!(Target))
        .map_err(|_| Failure::Profile)?;
    tokio::time::timeout(Timeout, async {
        let mut Stream = Open("armillary.pair")?;
        let mut Request = serde_json::to_vec(Target).map_err(|_| Failure::Profile)?;
        Request.push(b'\n');
        Stream
            .write_all(&Request)
            .await
            .map_err(|_| Failure::Carrier)?;
        let mut Data = Zeroizing::new(Vec::new());
        BufReader::new(Stream.take(LimitDeviceReplyBytes))
            .read_until(b'\n', &mut Data)
            .await
            .map_err(|_| Failure::Carrier)?;
        if Data.pop() != Some(b'\n') {
            return Err(Failure::PairingRejected);
        }
        let Grant: DevicePairingIssued =
            serde_json::from_slice(&Data).map_err(|_| Failure::PairingRejected)?;
        ValidateDocument("DevicePairingIssued", &serde_json::json!(Grant))
            .map_err(|_| Failure::PairingRejected)?;
        if Grant.HostId != Profile.Trust.HostId || &Grant.Target != Target {
            return Err(Failure::PairingRejected);
        }
        Ok(Grant)
    })
    .await
    .map_err(|_| Failure::Timeout)?
}

// Character devices cannot be registered safely with the socket reactor.
// Keep one independent backoff timer per direction. All syscalls are nonblocking.
struct Serial {
    File: File,
    Reading: Option<Pin<Box<tokio::time::Sleep>>>,
    Writing: Option<Pin<Box<tokio::time::Sleep>>>,
}

fn Progress<T>(
    Context: &mut Context<'_>,
    Wait: &mut Option<Pin<Box<tokio::time::Sleep>>>,
    Operation: impl FnOnce() -> io::Result<T>,
) -> Poll<io::Result<T>> {
    if let Some(Delay) = Wait {
        ready!(Delay.as_mut().poll(Context));
        *Wait = None;
    }
    match Operation() {
        Err(Error) if Error.kind() == io::ErrorKind::WouldBlock => {
            let mut Delay = Box::pin(tokio::time::sleep(Duration::from_millis(10)));
            if Delay.as_mut().poll(Context).is_ready() {
                Context.waker().wake_by_ref();
            } else {
                *Wait = Some(Delay);
            }
            Poll::Pending
        }
        Result => Poll::Ready(Result),
    }
}

fn Open(Name: &str) -> Result<Serial> {
    let mut Found = None;
    for Port in fs::read_dir("/sys/class/virtio-ports").map_err(|_| Failure::Carrier)? {
        let Port = Port.map_err(|_| Failure::Carrier)?;
        let Label = fs::read_to_string(Port.path().join("name")).map_err(|_| Failure::Carrier)?;
        if Label.trim_end() != Name {
            continue;
        }
        if Found.is_some() {
            return Err(Failure::Carrier);
        }
        let Device = fs::read_to_string(Port.path().join("dev")).map_err(|_| Failure::Carrier)?;
        let File = File::options()
            .read(true)
            .write(true)
            .custom_flags((OFlags::NONBLOCK | OFlags::NOFOLLOW).bits() as i32)
            .open(std::path::Path::new("/dev").join(Port.file_name()))
            .map_err(|_| Failure::Carrier)?;
        let Meta = File.metadata().map_err(|_| Failure::Carrier)?;
        if !Meta.file_type().is_char_device()
            || Meta.mode() & 0o777 != 0o600
            || Meta.uid() != rustix::process::geteuid().as_raw()
            || format!("{}:{}", major(Meta.rdev()), minor(Meta.rdev())) != Device.trim_end()
        {
            return Err(Failure::Carrier);
        }
        Found = Some(File);
    }
    Ok(Serial {
        File: Found.ok_or(Failure::Carrier)?,
        Reading: None,
        Writing: None,
    })
}

impl AsyncRead for Serial {
    fn poll_read(
        self: Pin<&mut Self>,
        Context: &mut Context<'_>,
        Buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let Serial { File, Reading, .. } = self.get_mut();
        let Size = ready!(Progress(Context, Reading, || File.read(Buffer.initialize_unfilled())))?;
        Buffer.advance(Size);
        Poll::Ready(Ok(()))
    }
}
impl AsyncWrite for Serial {
    fn poll_write(
        self: Pin<&mut Self>,
        Context: &mut Context<'_>,
        Buffer: &[u8],
    ) -> Poll<io::Result<usize>> {
        let Serial { File, Writing, .. } = self.get_mut();
        Progress(Context, Writing, || File.write(Buffer))
    }
    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}
