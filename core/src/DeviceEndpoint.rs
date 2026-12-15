//! One authenticated device HTTP/1 connection. No connection pool, automatic
//! reconnect, redirects, management credentials or TLS session cache.
mod Carrier;
mod Certificate;
pub(crate) mod Member;
mod Pairing;
#[cfg(target_os = "linux")]
pub mod Sandbox;
use ArmillaryProtocol::{
    CurrentProtocolVersion, DeviceCaller, DeviceCarrier, DeviceConnectionStatus,
    DeviceEndpointProfile, DeviceEndpointTrust, DeviceHello, DeviceHelloProof, DeviceRoutes,
    DeviceTransportAlpn, DeviceTransportBindingLabel, DeviceTransportKeyExchange,
    LimitDeviceBindingBytes, LimitDeviceHelloProofBytes, ProtocolHeader,
};
use aws_lc_rs::{
    rand::{SecureRandom, SystemRandom},
    signature::{ED25519, ML_DSA_65, UnparsedPublicKey},
};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Request, Response, StatusCode,
    body::{Bytes, Incoming},
    client::conn::http1::{self, SendRequest},
    header,
};
use hyper_util::rt::TokioIo;
use std::time::Duration;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpStream,
    task::JoinHandle,
};
use tokio_rustls::{
    TlsConnector,
    rustls::{ClientConfig, HandshakeKind, ProtocolVersion, pki_types::ServerName},
};
use zeroize::Zeroizing;

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    Profile,
    Carrier,
    Tls,
    Hello,
    Timeout,
    Disconnected,
    Redirect,
    PairingRejected,
    OutcomeUnknown,
}
type Result<T> = std::result::Result<T, Failure>;

struct Driver(JoinHandle<()>);
impl Drop for Driver {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub struct Connection {
    Http: SendRequest<Full<Bytes>>,
    _Driver: Driver,
    Status: DeviceConnectionStatus,
    Authority: String,
}

fn Verify(
    Trust: &DeviceEndpointTrust,
    Hello: &DeviceHello,
    Proof: &DeviceHelloProof,
    Binding: &[u8; LimitDeviceBindingBytes as usize],
) -> Result<()> {
    if Proof.Host.HostId != Trust.HostId {
        return Err(Failure::Hello);
    }
    let Record = Zeroizing::new(
        Hello
            .SigningInput(&Proof.Host, Binding)
            .map_err(|_| Failure::Hello)?,
    );
    let Decode = |Text: &str| hex::decode(Text).map_err(|_| Failure::Hello);
    UnparsedPublicKey::new(&ED25519, Decode(&Trust.Ed25519)?)
        .verify(&Record, &Decode(&Proof.Ed25519)?)
        .map_err(|_| Failure::Hello)?;
    UnparsedPublicKey::new(&ML_DSA_65, Decode(&Trust.MlDsa65)?)
        .verify(&Record, &Decode(&Proof.MlDsa65)?)
        .map_err(|_| Failure::Hello)
}

impl Connection {
    pub async fn Connect(Profile: &DeviceEndpointProfile, Timeout: Duration) -> Result<Self> {
        let Config = Certificate::Configuration(Profile)?;
        let Address = &Profile.Address;
        tokio::time::timeout(Timeout, async {
            let Stream = TcpStream::connect((Address.Host.as_str(), Address.Port as u16))
                .await
                .map_err(|_| Failure::Carrier)?;
            match Address.Carrier {
                DeviceCarrier::Tcp => Self::Handshake(Profile, Config, Stream).await,
                DeviceCarrier::WebSocket => {
                    let Carrier = Carrier::Connect(Address, Stream, Certificate::Roots()).await?;
                    let mut Verified = Self::Handshake(Profile, Config, Carrier).await?;
                    Verified.Status.ProxyTlsVerified = true;
                    Ok(Verified)
                }
            }
        })
        .await
        .map_err(|_| Failure::Timeout)?
    }

    async fn Handshake<I>(
        Profile: &DeviceEndpointProfile,
        Config: std::sync::Arc<ClientConfig>,
        Stream: I,
    ) -> Result<Self>
    where
        I: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let Address = &Profile.Address;
        let Name = ServerName::try_from(Address.Host.clone()).map_err(|_| Failure::Profile)?;
        let Stream = TlsConnector::from(Config)
            .connect(Name, Stream)
            .await
            .map_err(|_| Failure::Tls)?;
        let (_, Tls) = Stream.get_ref();
        let Group = Tls
            .negotiated_key_exchange_group()
            .and_then(|Group| Group.name().as_str());
        if Tls.protocol_version() != Some(ProtocolVersion::TLSv1_3)
            || Tls.alpn_protocol() != Some(DeviceTransportAlpn.as_bytes())
            || Group != Some(DeviceTransportKeyExchange)
            || Tls.is_early_data_accepted()
            || !matches!(
                Tls.handshake_kind(),
                Some(HandshakeKind::Full | HandshakeKind::FullWithHelloRetryRequest)
            )
        {
            return Err(Failure::Tls);
        }
        let Binding = Zeroizing::new(
            Tls.export_keying_material(
                [0; LimitDeviceBindingBytes as usize],
                DeviceTransportBindingLabel.as_bytes(),
                Some(&[]),
            )
            .map_err(|_| Failure::Tls)?,
        );
        let Authority = Carrier::Authority(Address);
        let (mut Http, Connection) = http1::handshake(TokioIo::new(Stream))
            .await
            .map_err(|_| Failure::Hello)?;
        let Task = Driver(tokio::spawn(async move {
            if Connection.with_upgrades().await.is_err() {
                crate::Diagnostic(format_args!("Device transport failed"));
            }
        }));
        let mut Random = [0u8; 32];
        SystemRandom::new()
            .fill(&mut Random)
            .map_err(|_| Failure::Hello)?;
        let Hello = DeviceHello {
            Version: serde_json::from_value(serde_json::json!(CurrentProtocolVersion))
                .map_err(|_| Failure::Hello)?,
            Challenge: hex::encode(Random),
            Capabilities: 0,
        };
        let Route = DeviceRoutes
            .iter()
            .find(|Entry| Entry.Caller == DeviceCaller::Hello)
            .ok_or(Failure::Hello)?;
        let Request = Request::post(Route.Http.Path)
            .header(header::HOST, &Authority)
            .header(ProtocolHeader, CurrentProtocolVersion)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Full::new(Bytes::from(
                serde_json::to_vec(&Hello).map_err(|_| Failure::Hello)?,
            )))
            .map_err(|_| Failure::Hello)?;
        let Response = Http
            .send_request(Request)
            .await
            .map_err(|_| Failure::Hello)?;
        if Response.status() != StatusCode::OK
            || Response.headers().get_all(ProtocolHeader).iter().count() != 1
            || Response.headers()[ProtocolHeader] != CurrentProtocolVersion
            || Response.headers().contains_key(header::LOCATION)
            || Response
                .headers()
                .get(header::CONTENT_TYPE)
                .is_none_or(|V| V != "application/json")
        {
            return Err(Failure::Hello);
        }
        let Bytes = Limited::new(Response.into_body(), LimitDeviceHelloProofBytes as usize)
            .collect()
            .await
            .map_err(|_| Failure::Hello)?
            .to_bytes();
        let Proof = DeviceHelloProof::Decode(&Bytes).map_err(|_| Failure::Hello)?;
        Verify(&Profile.Trust, &Hello, &Proof, &Binding)?;
        let Status = DeviceConnectionStatus {
            Address: Address.clone(),
            HostId: Proof.Host.HostId,
            Version: Hello.Version,
            TlsVersion: "1.3".into(),
            KeyExchange: DeviceTransportKeyExchange.into(),
            Alpn: DeviceTransportAlpn.into(),
            HostVerified: true,
            ProxyTlsVerified: false,
        };
        Ok(Self {
            Http,
            _Driver: Task,
            Status,
            Authority,
        })
    }

    pub fn Status(&self) -> &DeviceConnectionStatus {
        &self.Status
    }

    /// Always uses the socket whose handshake succeeded. A lost response
    /// is an uncertain outcome; this layer never retries even an empty body.
    async fn Send(&mut self, mut Request: Request<Full<Bytes>>) -> Result<Response<Incoming>> {
        if Request.uri().authority().is_some()
            || Request.uri().scheme().is_some()
            || Request.headers().contains_key(header::COOKIE)
            || Request.headers().contains_key(header::PROXY_AUTHORIZATION)
        {
            return Err(Failure::Profile);
        }
        Request.headers_mut().insert(
            header::HOST,
            self.Authority.parse().map_err(|_| Failure::Profile)?,
        );
        Request.headers_mut().insert(
            header::HeaderName::from_bytes(ProtocolHeader.as_bytes())
                .map_err(|_| Failure::Profile)?,
            header::HeaderValue::from_static(CurrentProtocolVersion),
        );
        // A shared connection is ready again once the previous reply is read.
        self.Http.ready().await.map_err(|_| Failure::Disconnected)?;
        let Response = self
            .Http
            .send_request(Request)
            .await
            .map_err(|_| Failure::Disconnected)?;
        if Response.status().is_redirection() {
            return Err(Failure::Redirect);
        }
        Ok(Response)
    }
}

#[cfg(test)]
mod Tests;
