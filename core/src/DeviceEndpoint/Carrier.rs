//! A single WSS upgrade with no redirects or HTTP credential source.
//! The stream owns the proxy socket for the lifetime of the inner TLS session.
use super::*;
use ArmillaryProtocol::{
    DeviceEndpointAddress, DeviceTransportWebSocketProtocol as Protocol,
    LimitDeviceCarrierFrameBytes, LimitDeviceCarrierIdleSeconds, LimitDeviceCarrierQueueBytes,
};
use futures_util::{Sink, Stream};
use std::{
    io,
    pin::Pin,
    task::{Context, Poll, ready},
};
use tokio::{
    io::ReadBuf,
    time::{Instant, Sleep},
};
use tokio_rustls::rustls::{self, RootCertStore};
use tokio_tungstenite::{
    WebSocketStream, client_async_with_config,
    tungstenite::{Message, client::IntoClientRequest, protocol::WebSocketConfig},
};

const Frame: usize = LimitDeviceCarrierFrameBytes as usize;
const Idle: Duration = Duration::from_secs(LimitDeviceCarrierIdleSeconds);

pub(super) fn Authority(Address: &DeviceEndpointAddress) -> String {
    if Address.Host.contains(':') {
        format!("[{}]:{}", Address.Host, Address.Port)
    } else {
        format!("{}:{}", Address.Host, Address.Port)
    }
}

pub(super) async fn Connect<I: AsyncRead + AsyncWrite + Unpin>(
    Address: &DeviceEndpointAddress,
    Stream: I,
    Roots: RootCertStore,
) -> Result<Binary<tokio_rustls::client::TlsStream<I>>> {
    let mut Outer =
        ClientConfig::builder_with_provider(rustls::crypto::aws_lc_rs::default_provider().into())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|_| Failure::Tls)?
            .with_root_certificates(Roots)
            .with_no_client_auth();
    Outer.alpn_protocols = vec![b"http/1.1".to_vec()];
    let Name = ServerName::try_from(Address.Host.clone()).map_err(|_| Failure::Profile)?;
    let Outer = TlsConnector::from(std::sync::Arc::new(Outer))
        .connect(Name, Stream)
        .await
        .map_err(|_| Failure::Tls)?;
    if Outer.get_ref().1.alpn_protocol() != Some(b"http/1.1") {
        return Err(Failure::Carrier);
    }
    let Path = DeviceRoutes
        .iter()
        .find(|Entry| Entry.Caller == DeviceCaller::Carrier)
        .ok_or(Failure::Carrier)?
        .Http
        .Path;
    let mut Request = format!("wss://{}{Path}", Authority(Address))
        .into_client_request()
        .map_err(|_| Failure::Carrier)?;
    Request.headers_mut().insert(
        header::SEC_WEBSOCKET_PROTOCOL,
        header::HeaderValue::from_static(Protocol),
    );
    let Config = WebSocketConfig::default()
        .read_buffer_size(Frame)
        .write_buffer_size(0)
        .max_write_buffer_size(LimitDeviceCarrierQueueBytes as usize)
        .max_frame_size(Some(Frame))
        .max_message_size(Some(Frame));
    let (Socket, Reply) = client_async_with_config(Request, Outer, Some(Config))
        .await
        .map_err(|_| Failure::Carrier)?;
    let Headers = Reply.headers();
    if Headers
        .get_all(header::SEC_WEBSOCKET_PROTOCOL)
        .iter()
        .count()
        != 1
        || Headers[header::SEC_WEBSOCKET_PROTOCOL] != Protocol
        || [
            header::LOCATION,
            header::SEC_WEBSOCKET_EXTENSIONS,
            header::TRANSFER_ENCODING,
            header::CONTENT_LENGTH,
        ]
        .iter()
        .any(|H| Headers.contains_key(H))
    {
        return Err(Failure::Carrier);
    }
    Ok(Binary::New(Socket))
}

pub(super) struct Binary<I> {
    Socket: WebSocketStream<I>,
    Left: Bytes,
    Deadline: Pin<Box<Sleep>>,
}

fn Closed(_: tokio_tungstenite::tungstenite::Error) -> io::Error {
    io::ErrorKind::BrokenPipe.into()
}

impl<I> Binary<I> {
    fn New(Socket: WebSocketStream<I>) -> Self {
        Self {
            Socket,
            Left: Bytes::new(),
            Deadline: Box::pin(tokio::time::sleep(Idle)),
        }
    }
    fn Check(&mut self, Cx: &mut Context<'_>) -> io::Result<()> {
        if self.Deadline.as_mut().poll(Cx).is_ready() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(())
    }
    fn Progress(&mut self) {
        self.Deadline.as_mut().reset(Instant::now() + Idle);
    }
}

impl<I: AsyncRead + AsyncWrite + Unpin> AsyncRead for Binary<I> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        Cx: &mut Context<'_>,
        Buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if Buf.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        while self.Left.is_empty() {
            self.Check(Cx)?;
            match ready!(Pin::new(&mut self.Socket).poll_next(Cx))
                .transpose()
                .map_err(Closed)?
            {
                Some(Message::Binary(Data)) if !Data.is_empty() => {
                    self.Left = Data;
                    self.Progress();
                }
                Some(Message::Ping(_) | Message::Pong(_)) => continue,
                Some(Message::Close(_)) | None => return Poll::Ready(Ok(())),
                _ => return Poll::Ready(Err(io::ErrorKind::InvalidData.into())),
            }
        }
        let Count = Buf.remaining().min(self.Left.len());
        Buf.put_slice(&self.Left.split_to(Count));
        Poll::Ready(Ok(()))
    }
}

impl<I: AsyncRead + AsyncWrite + Unpin> AsyncWrite for Binary<I> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        Cx: &mut Context<'_>,
        Data: &[u8],
    ) -> Poll<io::Result<usize>> {
        if Data.is_empty() {
            return Poll::Ready(Ok(0));
        }
        self.Check(Cx)?;
        let Count = Data.len().min(Frame);
        let mut Socket = Pin::new(&mut self.Socket);
        ready!(Socket.as_mut().poll_ready(Cx)).map_err(Closed)?;
        Socket
            .start_send(Message::binary(Bytes::copy_from_slice(&Data[..Count])))
            .map_err(Closed)?;
        self.Progress();
        Poll::Ready(Ok(Count))
    }
    fn poll_flush(mut self: Pin<&mut Self>, Cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.Check(Cx)?;
        Pin::new(&mut self.Socket).poll_flush(Cx).map_err(Closed)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, Cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.Check(Cx)?;
        Pin::new(&mut self.Socket).poll_close(Cx).map_err(Closed)
    }
}
