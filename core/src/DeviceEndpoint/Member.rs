//! Only member routes may use the device credential. Each request owns
//! the transport on which it verified the Host, including streaming replies.
use super::*;
use crate::{
    Registry::Endpoint,
    Transport::{Failure as Fault, Result as Outcome},
};
use std::sync::Arc;

pub(crate) struct Binding {
    pub Profile: DeviceEndpointProfile,
    pub Device: String,
    /// A sandbox guest reaches the Host only through its character devices.
    /// The Host serves each port as one continuous stream, so each port keeps
    /// one long-lived connection and opens a new one only after a hang-up.
    pub Sandbox: Option<Ports>,
}

#[derive(Default)]
pub(crate) struct Ports {
    Requests: tokio::sync::Mutex<Option<Connection>>,
    Calls: tokio::sync::Mutex<Option<Connection>>,
}
impl Ports {
    pub(crate) fn New(Opened: Option<Connection>) -> Self {
        Self {
            Requests: tokio::sync::Mutex::new(Opened),
            Calls: Default::default(),
        }
    }
}
pub(crate) enum Content {
    Empty,
    Json(Vec<u8>),
    Chunk(Vec<u8>),
    Upgrade(&'static str),
}

fn Invalid() -> Fault {
    Fault::New(
        "Device.Verification",
        "Unexpected device operation or response",
    )
}

impl Binding {
    pub fn Authority(&self) -> String {
        Carrier::Authority(&self.Profile.Address)
    }
    fn Route(&self, Endpoint: &Endpoint) -> Outcome<&'static ArmillaryProtocol::DeviceRoute> {
        let Path = Endpoint.Path.as_str();
        if Path.contains(['%', '?', '#', '\\'])
            || Path.split('/').any(|Part| matches!(Part, "." | ".."))
        {
            return Err(Invalid());
        }
        DeviceRoutes
            .iter()
            .find(|Route| {
                if !matches!(
                    Route.Caller,
                    DeviceCaller::Member
                        | DeviceCaller::Participant
                        | DeviceCaller::Source
                        | DeviceCaller::Destination
                ) || !Route
                    .Http
                    .Method
                    .eq_ignore_ascii_case(Endpoint.Method.as_str())
                {
                    return false;
                }
                let mut Given = Path.split('/');
                Route.Http.Path.split('/').all(|Part| {
                    Given.next().is_some_and(|Value| match Part {
                        "{DeviceId}" => Value == self.Device,
                        _ if Part.starts_with('{') => !Value.is_empty(),
                        _ => Value == Part,
                    })
                }) && Given.next().is_none()
            })
            .ok_or_else(Invalid)
    }

    fn Prepare(
        &self,
        Endpoint: &Endpoint,
        Content: Content,
    ) -> Outcome<(
        &'static ArmillaryProtocol::DeviceRoute,
        Request<Full<Bytes>>,
    )> {
        let Route = self.Route(Endpoint)?;
        let mut Path = Endpoint.Path.clone();
        if !Endpoint.Query.is_empty() {
            if Route.Http.Operation != "DeviceCalls" {
                return Err(Invalid());
            }
            Path.push('?');
            Path.push_str(
                &url::form_urlencoded::Serializer::new(String::new())
                    .extend_pairs(&Endpoint.Query)
                    .finish(),
            );
        }
        let mut Request = Request::builder().method(Endpoint.Method.clone()).uri(Path);
        let Body = match Content {
            Content::Empty => Vec::new(),
            Content::Json(Bytes) => {
                Request = Request.header(header::CONTENT_TYPE, "application/json");
                Bytes
            }
            Content::Chunk(Bytes) => {
                Request = Request.header(header::CONTENT_TYPE, "application/octet-stream");
                Bytes
            }
            Content::Upgrade(Protocol)
                if Route.Http.Operation == "BridgeTransfer" && Protocol == "armillary-bridge" =>
            {
                Request = Request
                    .header(header::CONNECTION, "upgrade")
                    .header(header::UPGRADE, Protocol);
                Vec::new()
            }
            _ => return Err(Invalid()),
        };
        if Body.len() as u64 > Route.RequestBytes {
            return Err(Invalid());
        }
        let Request = Request
            .body(Full::new(Bytes::from(Body)))
            .map_err(|_| Invalid())?;
        Ok((Route, Request))
    }

    pub async fn Exchange(
        &self,
        Endpoint: &Endpoint,
        Key: &str,
        Content: Content,
    ) -> Outcome<reqwest::Response> {
        let (Route, Request) = self.Prepare(Endpoint, Content)?;
        let Wait = Duration::from_secs(30);
        let Calls = Route.Http.Operation == "DeviceCalls";
        let Reply = match &self.Sandbox {
            #[cfg(target_os = "linux")]
            Some(_) if Route.Http.Operation == "BridgeTransfer" => return Err(Invalid()),
            #[cfg(target_os = "linux")]
            Some(Ports) => {
                use super::Sandbox::{Connect, Port};
                let (Shared, Port) = if Calls {
                    (&Ports.Calls, Port::Calls)
                } else {
                    (&Ports.Requests, Port::Requests)
                };
                let mut Held = Shared.lock().await;
                if Held.as_ref().is_some_and(|Open| Open.Http.is_closed()) {
                    *Held = None;
                }
                if Held.is_none() {
                    *Held = Some(
                        Connect(&self.Profile, Port, Wait)
                            .await
                            .map_err(crate::Device::Enrollment::ChannelError)?,
                    );
                }
                let Verified = Held.as_mut().ok_or_else(Invalid)?;
                let Reply = Verified.Authenticated(Route, Request, Key, Wait).await;
                if Reply.is_err() {
                    *Held = None;
                }
                Reply?
            }
            _ => {
                let mut Verified = Connection::Connect(&self.Profile, Wait)
                    .await
                    .map_err(crate::Device::Enrollment::ChannelError)?;
                let mut Reply = Verified.Authenticated(Route, Request, Key, Wait).await?;
                Reply.extensions_mut().insert(Arc::new(Verified));
                Reply
            }
        };
        let Response = if Reply.status().is_success() && Calls {
            Reply.map(reqwest::Body::wrap)
        } else {
            let Limit = if Route.Http.Operation == "DownloadTransferChunk" {
                ArmillaryProtocol::LimitTransferChunkBytes as usize
            } else {
                ArmillaryProtocol::LimitDeviceReplyBytes as usize
            };
            Reply.map(|Body| reqwest::Body::wrap(Limited::new(Body, Limit)))
        };
        Ok(Response.into())
    }
}

impl Connection {
    async fn Authenticated(
        &mut self,
        Route: &ArmillaryProtocol::DeviceRoute,
        mut Request: Request<Full<Bytes>>,
        Key: &str,
        Wait: Duration,
    ) -> Outcome<Response<Incoming>> {
        let Text = Zeroizing::new(format!("Bearer {Key}"));
        let mut Authorization = header::HeaderValue::from_str(&Text).map_err(|_| Invalid())?;
        Authorization.set_sensitive(true);
        Request
            .headers_mut()
            .insert(header::AUTHORIZATION, Authorization);
        let Reply = tokio::time::timeout(Wait, self.Send(Request))
            .await
            .map_err(|_| Fault::New("Connection.Failed", "Device request timed out"))?
            .map_err(crate::Device::Enrollment::ChannelError)?;
        let Status = Reply.status();
        if Reply.headers().get_all(ProtocolHeader).iter().count() != 1
            || Reply.headers()[ProtocolHeader] != CurrentProtocolVersion
            || Reply.headers().contains_key(header::LOCATION)
            || (!Status.is_client_error()
                && !Status.is_server_error()
                && Status.as_u16() != Route.Success)
            || (Status == StatusCode::SWITCHING_PROTOCOLS
                && Reply
                    .headers()
                    .get(header::UPGRADE)
                    .is_none_or(|Value| Value != "armillary-bridge"))
        {
            return Err(Invalid());
        }
        Ok(Reply)
    }
}
