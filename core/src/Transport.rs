use crate::DeviceEndpoint::Member::{Binding, Content};
use crate::Registry::{Endpoint, Operation, PathValue};
use ArmillaryProtocol::{
    ClassifyFault, CurrentProtocolVersion, ErrorInfo, Event, FaultClass, HeaderArtifactSession,
    HeaderContentSha256, HeaderIdempotencyKey, HeaderIfMatch, LimitArtifactBytes,
    LimitEventFrameBytes, ProtocolHeader, ProtocolMeta, ValidateDocument,
};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};
/// Length of a SHA-256 digest written in hexadecimal.
const Sha256HexLength: usize = 64;
#[derive(Debug, Clone)]
pub struct Failure {
    pub Code: String,
    /// The class the registry gives the code, or the one the Host sent with it.
    pub Class: FaultClass,
    pub Details: String,
    pub Params: Box<Value>,
    pub Rejected: bool,
}
impl Failure {
    pub fn New(Code: &str, Details: impl Into<String>) -> Self {
        Self {
            Code: Code.into(),
            Class: ClassifyFault(Code),
            Details: Details.into(),
            Params: Box::new(json!({})),
            Rejected: false,
        }
    }
    /// A Host that lacks what a request needs. The request was not sent, so
    /// it is known to be refused.
    pub fn Unsupported(Code: &str, Details: impl Into<String>) -> Self {
        Self {
            Class: FaultClass::Unsupported,
            Rejected: true,
            ..Self::New(Code, Details)
        }
    }
    /// Whether the fault is a connection to the server that failed or went silent.
    pub fn Disconnected(&self) -> bool {
        ConnectionFaults.contains(&self.Code.as_str())
    }
}
/// The codes of a connection that could not be made or kept. The client
/// raises them itself; no Host sends them.
pub const ConnectionFaults: &[&str] = &[
    "Connection.Client",
    "Connection.Failed",
    "Connection.Idle",
    "Connection.Stream",
    "Connection.Task",
];
pub type Result<T> = std::result::Result<T, Failure>;
async fn BoundedJson(mut Response: reqwest::Response, Limit: u64) -> Result<Value> {
    let mut Bytes = Vec::new();
    while let Some(Chunk) = Response
        .chunk()
        .await
        .map_err(|_| Failure::New("Connection.Failed", "Response interrupted"))?
    {
        if Bytes.len() as u64 + Chunk.len() as u64 > Limit {
            return Err(Failure::New(
                "Protocol.Invalid",
                "Response exceeds its byte limit",
            ));
        }
        Bytes.extend_from_slice(&Chunk);
    }
    tokio::task::spawn_blocking(move || {
        serde_json::from_slice(&Bytes)
            .map_err(|_| Failure::New("Protocol.Invalid", "Server returned invalid JSON"))
    })
    .await
    .map_err(|Error| Failure::New("Connection.Task", Error.to_string()))?
}
#[derive(Clone)]
pub struct Client {
    Bound: Option<std::sync::Arc<Binding>>,
    Client: reqwest::Client,
    Base: reqwest::Url,
    Key: String,
}
impl Client {
    pub(crate) fn Dedicated(
        Profile: ArmillaryProtocol::DeviceEndpointProfile,
        Device: String,
        Key: &str,
    ) -> Result<Self> {
        Self::Member(
            Binding {
                Profile,
                Device,
                Sandbox: None,
            },
            Key,
        )
    }
    /// A sandbox guest's client; `Opened` is the connection its pairing used.
    pub(crate) fn Sandboxed(
        Profile: ArmillaryProtocol::DeviceEndpointProfile,
        Device: String,
        Key: &str,
        Opened: Option<crate::DeviceEndpoint::Connection>,
    ) -> Result<Self> {
        Self::Member(
            Binding {
                Profile,
                Device,
                Sandbox: Some(crate::DeviceEndpoint::Member::Ports::New(Opened)),
            },
            Key,
        )
    }
    fn Member(Bound: Binding, Key: &str) -> Result<Self> {
        let Base = Address(&format!("https://{}", Bound.Authority()))?;
        let Client = reqwest::Client::builder().no_proxy().build().map_err(|_| {
            Failure::New("Connection.Client", "Cannot initialize device connection")
        })?;
        Ok(Self {
            Bound: Some(std::sync::Arc::new(Bound)),
            Client,
            Base,
            Key: Key.into(),
        })
    }
    pub(crate) fn MatchesMembership(
        &self,
        Profile: &ArmillaryProtocol::DeviceEndpointProfile,
        Device: &str,
        Key: &str,
    ) -> bool {
        self.Bound
            .as_ref()
            .is_some_and(|Member| &Member.Profile == Profile && Member.Device == Device)
            && self.Key == Key
    }
    pub(crate) fn PairedId(&self) -> Option<&str> {
        self.Bound.as_ref().map(|Member| Member.Device.as_str())
    }
    /// A client of `server` that sends the key stored in `keyFile`.
    pub async fn New(Server: &str, KeyFile: &Path) -> Result<Self> {
        // The channel is settled before the key is read.
        Channel(Server)?;
        let Key = ReadKey(KeyFile).await?;
        Self::WithKey(Server, Key.trim())
    }
    /// A client of `server` that sends `key`.
    pub fn WithKey(Server: &str, Key: &str) -> Result<Self> {
        Ok(Self {
            Bound: None,
            Client: Streaming(Server)?,
            Base: Address(Server)?,
            Key: Key.into(),
        })
    }
    /// The address of the server.
    pub fn Server(&self) -> &str {
        self.Base.as_str()
    }
    /// A client of the same server that sends `key`.
    pub fn Speaking(&self, Key: &str) -> Self {
        Self {
            Bound: self.Bound.clone(),
            Client: self.Client.clone(),
            Base: self.Base.clone(),
            Key: Key.into(),
        }
    }
    /// The address of an endpoint on the selected server, with its query pairs encoded.
    fn Url(&self, Endpoint: &Endpoint) -> Result<reqwest::Url> {
        let mut Url = self
            .Base
            .join(&Endpoint.Path)
            .map_err(|_| Failure::New("Argument.Path", "Invalid API path"))?;
        if Url.origin() != self.Base.origin() {
            return Err(Failure::New(
                "Argument.Path",
                "API path must stay on the selected server",
            ));
        }
        if !Endpoint.Query.is_empty() {
            Url.query_pairs_mut().extend_pairs(&Endpoint.Query);
        }
        Ok(Url)
    }
    fn Request(&self, Endpoint: &Endpoint) -> Result<reqwest::RequestBuilder> {
        if self.Bound.is_some() {
            return Err(Failure::New(
                "Device.Verification",
                "Management request refused on a device connection",
            ));
        }
        Ok(self
            .Client
            .request(Endpoint.Method.clone(), self.Url(Endpoint)?)
            .bearer_auth(&self.Key)
            .header(ProtocolHeader, CurrentProtocolVersion))
    }
    pub async fn Discover(&self) -> Result<ProtocolMeta> {
        let Value = self
            .Json(&Operation::Discover.Endpoint(&[])?, None, None, None)
            .await?;
        ValidateDocument("ProtocolMeta", &Value)
            .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
        let Meta: ProtocolMeta = serde_json::from_value(Value)
            .map_err(|Error| Failure::New("Protocol.Invalid", Error.to_string()))?;
        if !Meta
            .SupportedProtocols
            .iter()
            .any(|Version| Version == CurrentProtocolVersion)
        {
            return Err(Failure::New(
                "Protocol.UnsupportedVersion",
                "Server does not support this client protocol",
            ));
        }
        Ok(Meta)
    }
    pub async fn Json(
        &self,
        Endpoint: &Endpoint,
        Body: Option<Value>,
        Key: Option<&str>,
        Expected: Option<u64>,
    ) -> Result<Value> {
        if let Some(Member) = &self.Bound {
            if Key.is_some() || Expected.is_some() {
                return Err(Failure::New(
                    "Device.Verification",
                    "Unexpected management headers",
                ));
            }
            let Content = match Body {
                Some(Value) => Content::Json(
                    serde_json::to_vec(&Value)
                        .map_err(|_| Failure::New("Protocol.Invalid", "Invalid request"))?,
                ),
                None => Content::Empty,
            };
            let Response = Member.Exchange(Endpoint, &self.Key, Content).await?;
            let Status = Response.status();
            let Value = tokio::time::timeout(
                Duration::from_secs(30),
                BoundedJson(Response, ArmillaryProtocol::LimitDeviceReplyBytes),
            )
            .await
            .map_err(|_| Failure::New("Connection.Failed", "Device response timed out"))??;
            return if Status.is_success() {
                Ok(Value)
            } else {
                Err(FromWire(&Value, Status.is_client_error()))
            };
        }
        let mut Request = self.Request(Endpoint)?.timeout(Duration::from_secs(30));
        if let Some(Body) = Body {
            Request = Request.json(&Body);
        }
        if let Some(Key) = Key {
            Request = Request.header(HeaderIdempotencyKey, Key);
        }
        if let Some(Expected) = Expected {
            Request = Request.header(HeaderIfMatch, Expected.to_string());
        }
        let Response = Request.send().await.map_err(|_| {
            Failure::New("Connection.Failed", "Server request could not be completed")
        })?;
        let Status = Response.status();
        let Success = Status.is_success();
        let Limit = match Endpoint.Response {
            Some("JobObservation") => Some(ArmillaryProtocol::LimitJobObservationBytes),
            Some("JobInteractionReceipt") => Some(
                ArmillaryProtocol::LimitJobObservationBytes
                    + ArmillaryProtocol::LimitJobInteractionBytes,
            ),
            _ => None,
        };
        let Value = if let Some(Limit) = Limit {
            BoundedJson(Response, Limit).await?
        } else {
            Response
                .json::<Value>()
                .await
                .map_err(|_| Failure::New("Protocol.Invalid", "Server returned invalid JSON"))?
        };
        if !Success {
            return Err(FromWire(&Value, Status.is_client_error()));
        }
        Ok(Value)
    }
    pub async fn Events(&self, Session: &str, After: u64) -> Result<reqwest::Response> {
        let Endpoint = Operation::SessionEvents
            .Endpoint(&[("SessionId", PathValue::Identifier(Session))])?
            .With("After", After);
        self.Stream(&Endpoint).await
    }
    /// The event stream of one model call after a status sequence.
    pub async fn CallEvents(&self, Call: &str, After: u64) -> Result<reqwest::Response> {
        let Endpoint = Operation::ModelCallEvents
            .Endpoint(&[("CallId", PathValue::Identifier(Call))])?
            .With("After", After);
        self.Stream(&Endpoint).await
    }
    /// The attention event stream after a sequence.
    pub async fn AttentionEvents(&self, After: u64) -> Result<reqwest::Response> {
        let Endpoint = Operation::AttentionEvents
            .Endpoint(&[])?
            .With("After", After);
        self.Stream(&Endpoint).await
    }
    /// The stream of the calls this device is to run.
    /// The calls of `device`, which this machine, named `host`, answers.
    pub async fn DeviceCalls(&self, Device: &str, Host: &str) -> Result<reqwest::Response> {
        let Endpoint = if self.Bound.is_some() {
            Operation::DeviceCalls
                .Endpoint(&[("DeviceId", PathValue::Identifier(Device))])?
                .With("Host", Host)
                .With("Recall", "true")
        } else {
            Self::DeviceEndpoint(Device, Host, &self.Discover().await?)?
        };
        self.Stream(&Endpoint).await
    }
    fn DeviceEndpoint(Device: &str, Host: &str, Meta: &ProtocolMeta) -> Result<Endpoint> {
        let Endpoint = Operation::DeviceCalls
            .Endpoint(&[("DeviceId", PathValue::Identifier(Device))])?
            .With("Host", Host);
        Ok(if crate::Registry::Feature::DeviceRecall.ProvidedBy(Meta) {
            Endpoint.With("Recall", "true")
        } else {
            Endpoint
        })
    }
    async fn Stream(&self, Endpoint: &Endpoint) -> Result<reqwest::Response> {
        let Response = if let Some(Member) = &self.Bound {
            Member.Exchange(Endpoint, &self.Key, Content::Empty).await?
        } else {
            self.Request(Endpoint)?
                .send()
                .await
                .map_err(|_| Failure::New("Connection.Failed", "Could not open event stream"))?
        };
        if !Response.status().is_success() {
            let Value = Response
                .json::<Value>()
                .await
                .map_err(|_| Failure::New("Protocol.Invalid", "Invalid event stream error"))?;
            return Err(FromWire(&Value, false));
        }
        Ok(Response)
    }
    pub async fn ImportSessionAttachment(
        &self,
        Session: &str,
        Bytes: Vec<u8>,
    ) -> Result<ArmillaryProtocol::ArtifactRef> {
        use sha2::{Digest, Sha256};
        let Endpoint = Operation::ImportSessionAttachment
            .Endpoint(&[("SessionId", PathValue::Identifier(Session))])?;
        let Hash = format!("{:x}", Sha256::digest(&Bytes));
        let Size = Bytes.len().to_string();
        let Response = self
            .Request(&Endpoint)?
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            .body(Bytes)
            .timeout(Duration::from_secs(30))
            .send()
            .await
            .map_err(|_| Failure::New("Connection.Failed", "Could not import media attachment"))?;
        let Status = Response.status();
        let Value = BoundedJson(Response, ArmillaryProtocol::LimitRequestBytes).await?;
        if !Status.is_success() {
            return Err(FromWire(&Value, Status.is_client_error()));
        }
        ValidateDocument("ArtifactRef", &Value)
            .map_err(|Reason| Failure::New("Protocol.Invalid", Reason))?;
        let Artifact: ArmillaryProtocol::ArtifactRef = serde_json::from_value(Value)
            .map_err(|Reason| Failure::New("Protocol.Invalid", Reason.to_string()))?;
        if Artifact.Owner.Kind != "Session"
            || Artifact.Owner.Id != Session
            || Artifact.Size != Size
            || Artifact.Sha256 != Hash
            || !matches!(
                (
                    Artifact.MediaType.as_str(),
                    Artifact.Metadata["Kind"].as_str()
                ),
                ("image/png" | "image/jpeg", Some("ImageAttachment"))
                    | ("audio/wav", Some("AudioAttachment"))
            )
        {
            return Err(Failure::New(
                "Artifact.Identity",
                "Media attachment receipt differs from the submitted file",
            ));
        }
        Ok(Artifact)
    }
    /// Sends bytes to an operation that takes them and answers with JSON.
    pub async fn PutBytes(&self, Endpoint: &Endpoint, Bytes: Vec<u8>) -> Result<Value> {
        let Response = if let Some(Member) = &self.Bound {
            Member
                .Exchange(Endpoint, &self.Key, Content::Chunk(Bytes))
                .await?
        } else {
            self.Request(Endpoint)?
                .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
                .body(Bytes)
                .timeout(Duration::from_secs(300))
                .send()
                .await
                .map_err(|_| {
                    Failure::New("Connection.Failed", "Server request could not be completed")
                })?
        };
        let Status = Response.status();
        let Value = BoundedJson(Response, ArmillaryProtocol::LimitRequestBytes).await?;
        if !Status.is_success() {
            return Err(FromWire(&Value, Status.is_client_error()));
        }
        Ok(Value)
    }
    /// The connection of an operation, upgraded to `protocol`.
    pub async fn Upgrade(
        &self,
        Endpoint: &Endpoint,
        Protocol: &'static str,
    ) -> Result<reqwest::Upgraded> {
        let Response = if let Some(Member) = &self.Bound {
            Member
                .Exchange(Endpoint, &self.Key, Content::Upgrade(Protocol))
                .await?
        } else {
            self.Request(Endpoint)?
                .header(reqwest::header::CONNECTION, "upgrade")
                .header(reqwest::header::UPGRADE, Protocol)
                .send()
                .await
                .map_err(|_| {
                    Failure::New("Connection.Failed", "Server request could not be completed")
                })?
        };
        if Response.status() != reqwest::StatusCode::SWITCHING_PROTOCOLS {
            let Client = Response.status().is_client_error();
            let Value = Response
                .json::<Value>()
                .await
                .map_err(|_| Failure::New("Protocol.Invalid", "Server returned invalid JSON"))?;
            return Err(FromWire(&Value, Client));
        }
        Response
            .upgrade()
            .await
            .map_err(|_| Failure::New("Connection.Failed", "The connection could not be upgraded"))
    }
    /// The bytes an operation answers with, and the SHA-256 it gives them.
    pub async fn GetBytes(
        &self,
        Endpoint: &Endpoint,
        Limit: u64,
    ) -> Result<(Vec<u8>, Option<String>)> {
        let mut Response = if let Some(Member) = &self.Bound {
            Member.Exchange(Endpoint, &self.Key, Content::Empty).await?
        } else {
            self.Request(Endpoint)?
                .timeout(Duration::from_secs(300))
                .send()
                .await
                .map_err(|_| {
                    Failure::New("Connection.Failed", "Server request could not be completed")
                })?
        };
        if !Response.status().is_success() {
            let Client = Response.status().is_client_error();
            let Value = Response
                .json::<Value>()
                .await
                .map_err(|_| Failure::New("Protocol.Invalid", "Server returned invalid JSON"))?;
            return Err(FromWire(&Value, Client));
        }
        let Hash = Response
            .headers()
            .get(HeaderContentSha256)
            .and_then(|Header| Header.to_str().ok())
            .map(str::to_owned);
        let mut Bytes = Vec::new();
        while let Some(Chunk) = Response
            .chunk()
            .await
            .map_err(|_| Failure::New("Connection.Failed", "The download was interrupted"))?
        {
            if (Bytes.len() + Chunk.len()) as u64 > Limit {
                return Err(Failure::New(
                    "Protocol.Invalid",
                    "The answer exceeds its size",
                ));
            }
            Bytes.extend_from_slice(&Chunk);
        }
        Ok((Bytes, Hash))
    }
    pub async fn Artifact(&self, Session: &str, Id: &str) -> Result<Vec<u8>> {
        use sha2::{Digest, Sha256};
        let Endpoint = Operation::GetArtifact
            .Endpoint(&[("ArtifactId", PathValue::Identifier(Id))])?
            .With("SessionId", Segment(Session)?);
        let mut Response = self
            .Request(&Endpoint)?
            .timeout(Duration::from_secs(30))
            .send()
            .await
            .map_err(|_| Failure::New("Connection.Failed", "Could not download artifact"))?;
        if !Response.status().is_success() {
            let Value = Response
                .json::<Value>()
                .await
                .map_err(|_| Failure::New("Protocol.Invalid", "Invalid artifact error"))?;
            return Err(FromWire(&Value, false));
        }
        let Identity = || Failure::New("Artifact.Identity", "Artifact response identity differs");
        let Hash = Response
            .headers()
            .get(HeaderContentSha256)
            .and_then(|Header| Header.to_str().ok())
            .filter(|Hash| Hash.len() == Sha256HexLength)
            .ok_or_else(Identity)?
            .to_string();
        if Response
            .headers()
            .get(HeaderArtifactSession)
            .and_then(|Header| Header.to_str().ok())
            != Some(Session)
        {
            return Err(Identity());
        }
        let mut Bytes = Vec::new();
        while let Some(Chunk) = Response
            .chunk()
            .await
            .map_err(|_| Failure::New("Connection.Failed", "Artifact download interrupted"))?
        {
            if (Bytes.len() + Chunk.len()) as u64 > LimitArtifactBytes {
                return Err(Failure::New(
                    "Artifact.Limit",
                    "Artifact exceeds 32 MiB export limit",
                ));
            }
            Bytes.extend_from_slice(&Chunk);
        }
        if format!("{:x}", Sha256::digest(&Bytes)) != Hash {
            return Err(Failure::New("Artifact.Hash", "Artifact checksum differs"));
        }
        Ok(Bytes)
    }
}
/// A file the server publishes beside its console. The key is not sent.
pub async fn Published(Server: &str, Path: &str) -> Result<reqwest::Response> {
    let (Base, Local) = Channel(Server)?;
    let Url = Base
        .join(Path)
        .map_err(|_| Failure::New("Argument.Path", "Invalid path"))?;
    let mut Builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .read_timeout(Duration::from_secs(30));
    if Local {
        Builder = Builder.no_proxy();
    }
    let Response = Builder
        .build()
        .map_err(|_| Failure::New("Connection.Client", "Could not initialize transport"))?
        .get(Url)
        .send()
        .await
        .map_err(|_| Failure::New("Connection.Failed", "Server request could not be completed"))?;
    match Response.status() {
        Status if Status.is_success() => Ok(Response),
        reqwest::StatusCode::NOT_FOUND => Err(Failure::New("Client.UpdateAbsent", Path)),
        Status => Err(Failure::New("Connection.Failed", Status.to_string())),
    }
}
/// An HTTP client for requests to a server that may last.
pub fn Streaming(Server: &str) -> Result<reqwest::Client> {
    let mut Builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5));
    if Channel(Server)?.1 {
        Builder = Builder.no_proxy();
    }
    Builder
        .build()
        .map_err(|_| Failure::New("Connection.Client", "Could not initialize transport"))
}
/// The address of a server.
pub fn Address(Server: &str) -> Result<reqwest::Url> {
    Ok(Channel(Server)?.0)
}
/// The address of a server and whether it is on this machine. Every request
/// carries the key, so a key is sent only over TLS or to a loopback address.
fn Channel(Server: &str) -> Result<(reqwest::Url, bool)> {
    let Base = reqwest::Url::parse(Server)
        .map_err(|_| Failure::New("Argument.Server", "Invalid server URL"))?;
    if !["http", "https"].contains(&Base.scheme())
        || !Base.username().is_empty()
        || Base.password().is_some()
        || Base.query().is_some()
        || Base.fragment().is_some()
    {
        return Err(Failure::New(
            "Argument.Server",
            "Server URL must not contain credentials, query or fragment",
        ));
    }
    // A URL writes an IPv6 host in brackets.
    let Local = Base.host_str().is_some_and(|Host| {
        Host == "localhost"
            || Host
                .trim_start_matches('[')
                .trim_end_matches(']')
                .parse::<std::net::IpAddr>()
                .is_ok_and(|Address| Address.is_loopback())
    });
    if Base.scheme() == "http" && !Local {
        return Err(Failure::New(
            "Argument.InsecureServer",
            "The key is not sent over HTTP to a non-loopback address",
        ));
    }
    Ok((Base, Local))
}
/// The key file is a credential: it is accepted only while no one but its
/// owner can read or write it.
pub async fn ReadKey(Path: &Path) -> Result<String> {
    let Unavailable = || Failure::New("File.Key", "Key file is unavailable");
    let Metadata = tokio::fs::metadata(Path).await.map_err(|_| Unavailable())?;
    if crate::Platform::SharedPermissions(&Metadata) {
        return Err(Failure::New(
            "File.KeyPermissions",
            "Key file must have mode 0600",
        ));
    }
    tokio::fs::read_to_string(Path)
        .await
        .map_err(|_| Unavailable())
}
pub fn Segment(Value: &str) -> Result<&str> {
    if Value.is_empty()
        || !Value
            .bytes()
            .all(|Byte| Byte.is_ascii_alphanumeric() || b"-_.".contains(&Byte))
        || Value == "."
        || Value == ".."
    {
        return Err(Failure::New("Argument.Identifier", "Invalid identifier"));
    }
    Ok(Value)
}
/// The failure a response body reports. `rejected` says whether the status
/// settles that the request was refused; a body without a structured error
/// settles nothing and is itself a protocol fault.
fn FromWire(Value: &Value, Rejected: bool) -> Failure {
    match serde_json::from_value::<ErrorInfo>(Value["Error"].clone()) {
        Ok(Error) => Failure {
            Code: Error.Code,
            Class: Error.Class,
            Details: Error.Message,
            Params: Box::new(Error.Params),
            Rejected,
        },
        Err(_) => Failure::New("Protocol.Invalid", "Invalid structured error"),
    }
}

pub struct Projection {
    pub Session: String,
    pub Cursor: u64,
}
impl Projection {
    pub fn Accept(&mut self, Event: &Event) -> Result<bool> {
        let Some(Next) = self.NextCursor(Event)? else {
            return Ok(false);
        };
        self.Cursor = Next;
        Ok(true)
    }
    pub(crate) fn NextCursor(&self, Event: &Event) -> Result<Option<u64>> {
        if Event.SessionId != self.Session {
            return Err(Failure::New(
                "Events.Session",
                "Event belongs to another session",
            ));
        }
        let Sequence = Event
            .Sequence
            .parse::<u64>()
            .map_err(|_| Failure::New("Events.Sequence", "Invalid event sequence"))?;
        if Event.EventId != format!("{}:{Sequence}", self.Session) {
            return Err(Failure::New(
                "Events.Id",
                "Event ID disagrees with sequence",
            ));
        }
        if Sequence <= self.Cursor {
            return Ok(None);
        }
        if self.Cursor.checked_add(1) != Some(Sequence) {
            return Err(Failure::New(
                "Events.Gap",
                "Event gap requires a snapshot reload",
            ));
        }
        if !KnownEvent(&Event.Type) {
            return Err(Failure::New(
                "Protocol.CriticalEvent",
                "Unknown critical event",
            ));
        }
        Ok(Some(Sequence))
    }
}
pub fn KnownEvent(Kind: &str) -> bool {
    [
        "Session.State",
        "Session.Settings",
        "Session.ApprovalMode",
        "Run.Accepted",
        "Run.State",
        "Message.Committed",
        "Tool.Intent",
        "Tool.Result",
        "Approval.Requested",
        "Approval.Decided",
        "Checkpoint.Saved",
        "Model.Text",
        "Model.Reasoning",
        "Model.Usage",
    ]
    .contains(&Kind)
        || Kind.starts_with("Extension.")
}
/// One server-sent event: its type, its ID and its JSON data.
pub struct Frame {
    pub Kind: String,
    pub Id: String,
    pub Data: Value,
}
/// Splits a server-sent event stream into frames. A `Protocol.Error` frame
/// ends the stream with the fault it names.
#[derive(Default)]
pub struct FrameDecoder {
    Pending: Vec<u8>,
    Data: Vec<String>,
    EventType: String,
    EventId: String,
}
impl FrameDecoder {
    pub fn Push(&mut self, Bytes: &[u8]) -> Result<Vec<Frame>> {
        self.Pending.extend_from_slice(Bytes);
        let mut Frames = Vec::new();
        while let Some(End) = self.Pending.iter().position(|Byte| *Byte == b'\n') {
            let Raw: Vec<_> = self.Pending.drain(..=End).collect();
            let Line = std::str::from_utf8(&Raw)
                .map_err(|_| Failure::New("Protocol.Utf8", "Invalid UTF-8 event stream"))?
                .trim_end_matches(['\r', '\n']);
            if Line.is_empty() {
                if !self.Data.is_empty() {
                    let Raw = self.Data.join("\n");
                    self.Data.clear();
                    let Data: Value = serde_json::from_str(&Raw)
                        .map_err(|_| Failure::New("Protocol.Json", "Invalid event JSON"))?;
                    if self.EventType == "Protocol.Error" {
                        // The Host ends a stream with the code of the fault that ended it.
                        let Code = Data["Code"].as_str().ok_or_else(|| {
                            Failure::New("Protocol.Invalid", "Stream fault carries no code")
                        })?;
                        return Err(Failure::New(
                            Code,
                            "Event stream requires resynchronization",
                        ));
                    }
                    Frames.push(Frame {
                        Kind: std::mem::take(&mut self.EventType),
                        Id: std::mem::take(&mut self.EventId),
                        Data,
                    });
                }
                self.EventType.clear();
                self.EventId.clear();
            } else if let Some(Value) = Line.strip_prefix("data:") {
                // Server-sent events allow one optional space after the field name.
                self.Data
                    .push(Value.strip_prefix(' ').unwrap_or(Value).into());
            } else if let Some(Value) = Line.strip_prefix("event:") {
                self.EventType = Value.trim().into();
            } else if let Some(Value) = Line.strip_prefix("id:") {
                self.EventId = Value.trim().into();
            }
            if self.Data.iter().map(String::len).sum::<usize>() as u64 > LimitEventFrameBytes {
                return Err(Failure::New(
                    "Protocol.Limit",
                    "Event frame exceeds size limit",
                ));
            }
        }
        if self.Pending.len() as u64 > LimitEventFrameBytes {
            return Err(Failure::New(
                "Protocol.Limit",
                "Event line exceeds size limit",
            ));
        }
        Ok(Frames)
    }
}
/// Decodes a Session's event stream.
#[derive(Default)]
pub struct SseDecoder {
    Frames: FrameDecoder,
}
impl SseDecoder {
    pub fn Push(&mut self, Bytes: &[u8]) -> Result<Vec<Event>> {
        let mut Events = Vec::new();
        for Frame in self.Frames.Push(Bytes)? {
            ValidateDocument("Event", &Frame.Data)
                .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
            let Event: Event = serde_json::from_value(Frame.Data)
                .map_err(|Error| Failure::New("Protocol.Invalid", Error.to_string()))?;
            if Frame.Id != Event.EventId {
                return Err(Failure::New("Events.Id", "SSE ID disagrees with payload"));
            }
            Events.push(Event);
        }
        Ok(Events)
    }
}
/// Decodes the attention event stream; an event's SSE id is its sequence.
#[derive(Default)]
pub struct AttentionDecoder {
    Frames: FrameDecoder,
}
impl AttentionDecoder {
    pub fn Push(&mut self, Bytes: &[u8]) -> Result<Vec<ArmillaryProtocol::AttentionEvent>> {
        let mut Events = Vec::new();
        for Frame in self.Frames.Push(Bytes)? {
            ValidateDocument("AttentionEvent", &Frame.Data)
                .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
            let Event: ArmillaryProtocol::AttentionEvent = serde_json::from_value(Frame.Data)
                .map_err(|Error| Failure::New("Protocol.Invalid", Error.to_string()))?;
            if Frame.Id != Event.Sequence {
                return Err(Failure::New("Events.Id", "SSE ID disagrees with payload"));
            }
            Events.push(Event);
        }
        Ok(Events)
    }
}
/// Decodes the event stream of one model call. Status events carry the ID
/// `call:sequence`; live output deltas carry none.
pub struct CallDecoder {
    Call: String,
    Frames: FrameDecoder,
}
impl CallDecoder {
    pub fn New(Call: &str) -> Self {
        Self {
            Call: Call.into(),
            Frames: FrameDecoder::default(),
        }
    }
    pub fn Push(&mut self, Bytes: &[u8]) -> Result<Vec<ArmillaryProtocol::ModelCallEvent>> {
        let mut Events = Vec::new();
        for Frame in self.Frames.Push(Bytes)? {
            ValidateDocument("ModelCallEvent", &Frame.Data)
                .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
            let Event: ArmillaryProtocol::ModelCallEvent = serde_json::from_value(Frame.Data)
                .map_err(|Error| Failure::New("Protocol.Invalid", Error.to_string()))?;
            let Expected = if Event.Kind == "Output.Delta" {
                String::new()
            } else {
                format!("{}:{}", self.Call, Event.Sequence)
            };
            if Frame.Id != Expected {
                return Err(Failure::New("Events.Id", "SSE ID disagrees with payload"));
            }
            Events.push(Event);
        }
        Ok(Events)
    }
}

/// A replacement snapshot must belong to the observer before its cursor is trusted.
pub fn ValidateSnapshot(Value: &Value, Session: &str) -> Result<u64> {
    let Invalid = |Message: &str| Failure::New("Protocol.Identity", Message);
    ValidateDocument("SessionView", &Value["Session"])
        .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    if Value["Session"]["Id"] != Session || Value["Cursor"] != Value["Session"]["Cursor"] {
        return Err(Invalid("Snapshot identity disagrees"));
    }
    let Cursor = Value["Cursor"]
        .as_str()
        .and_then(|Text| Text.parse::<u64>().ok())
        .ok_or_else(|| Invalid("Invalid snapshot cursor"))?;
    for (Field, Schema) in [
        ("Messages", "Message"),
        ("Runs", "RunView"),
        ("Approvals", "ApprovalView"),
    ] {
        for Item in Value[Field]
            .as_array()
            .ok_or_else(|| Invalid("Invalid snapshot collection"))?
        {
            ValidateDocument(Schema, Item)
                .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
            if Field != "Messages" && Item["SessionId"] != Session {
                return Err(Invalid("Run or approval belongs to another session"));
            }
        }
    }
    if let Some(Context) = Value.get("SourceMemoryContext") {
        ValidateDocument("SourceMemoryContext", Context)
            .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
        if Context["SessionId"] != Session
            || Context.get("Execution").is_some()
            || !Value["Runs"]
                .as_array()
                .is_some_and(|Runs| Runs.iter().any(|Run| Run["Id"] == Context["RunId"]))
        {
            return Err(Failure::New(
                "Protocol.Identity",
                "Source context belongs to another Session or Run",
            ));
        }
    }
    if let Some(Checkpoint) = Value.get("Compaction") {
        ValidateDocument("ContextCompaction", Checkpoint)
            .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
        if Checkpoint["SessionId"] != Session {
            return Err(Invalid("Compaction belongs to another session"));
        }
    }
    if let Some(State) = Value.get("AutomaticCompaction") {
        ValidateDocument("AutomaticCompactionState", State)
            .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
        if State["LastAttempt"]["SessionId"] != Session {
            return Err(Invalid("Automatic attempt belongs to another session"));
        }
    }
    if let Some(Measurement) = Value.get("ContextMeasurement") {
        ValidateDocument("ContextMeasurement", Measurement)
            .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    }
    if let Some(Jobs) = Value.get("Jobs") {
        for Job in Jobs
            .as_array()
            .ok_or_else(|| Invalid("Invalid job collection"))?
        {
            ValidateDocument("JobSummary", Job)
                .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
            if Job["SessionId"] != Session {
                return Err(Invalid("Job belongs to another Session"));
            }
        }
    }
    Ok(Cursor)
}

#[cfg(test)]
mod WireTests {
    use super::*;
    #[test]
    fn SettingsEventsAdvanceTheProjection() {
        let Event: Event = serde_json::from_value(json!({"ProtocolVersion":"3.0","SessionId":"s","Sequence":"2","EventId":"s:2","Type":"Session.Settings",
            "Payload":{"Revision":1,"Controls":{"temperature":0.4},"InstructionsMode":"Append"}})).unwrap();
        let mut Projection = Projection {
            Session: "s".into(),
            Cursor: 1,
        };
        assert!(Projection.Accept(&Event).unwrap());
        assert_eq!(Projection.Cursor, 2);
    }
    #[test]
    fn WireFailuresCarryTheClassTheHostSent() {
        let Body = json!({"Error":{"Code":"Research.Scope","Class":"Forbidden","Message":"Outside scope","Params":{"Host":"example"},"RequestId":"Request","Retryable":false}});
        let Failure = FromWire(&Body, true);
        assert_eq!(Failure.Code, "Research.Scope");
        assert_eq!(Failure.Class, FaultClass::Forbidden);
        assert_eq!(Failure.Details, "Outside scope");
        assert_eq!(*Failure.Params, json!({"Host":"example"}));
        assert!(Failure.Rejected);
        assert_eq!(
            Failure::New("Workspace.NotAuthorized", "").Class,
            FaultClass::Forbidden
        );
        // A body without a structured error settles nothing about the request.
        for Body in [
            json!({}),
            json!({"Error":{"Code":"Research.Scope","Message":"Outside scope"}}),
            json!({"Error":"Text"}),
        ] {
            let Failure = FromWire(&Body, true);
            assert_eq!(Failure.Code, "Protocol.Invalid");
            assert!(!Failure.Rejected);
        }
    }
}

#[cfg(test)]
mod CredentialTests {
    use super::*;
    fn KeyFile() -> (tempfile::TempDir, std::path::PathBuf) {
        let Directory = tempfile::tempdir().unwrap();
        let Path = Directory.path().join("key");
        crate::Durable::ReplaceFile(&Path, b"Fixture").unwrap();
        (Directory, Path)
    }
    async fn Code(Server: &str, Path: &Path) -> Option<String> {
        Client::New(Server, Path)
            .await
            .err()
            .map(|Failure| Failure.Code)
    }
    #[tokio::test]
    async fn KeyIsRefusedOverHttpToANonLoopbackAddress() {
        let (_Directory, Path) = KeyFile();
        for Server in [
            "http://armillary.example",
            "http://192.168.0.10:8642",
            "http://[2001:db8::1]:8642",
            "http://localhost.example",
        ] {
            assert_eq!(
                Code(Server, &Path).await.as_deref(),
                Some("Argument.InsecureServer"),
                "{Server}"
            );
        }
        for Server in [
            "https://armillary.example",
            "http://127.0.0.1:8642",
            "http://[::1]:8642",
            "http://localhost:8642",
        ] {
            assert_eq!(Code(Server, &Path).await, None, "{Server}");
        }
    }
    #[test]
    fn OnlyAdvertisingHostsReceiveTheRecallDeclaration() {
        let Client = Client::WithKey("http://127.0.0.1:8642", "fixture").unwrap();
        let mut Meta = ProtocolMeta {
            DisplayName: None,
            ServerInstanceId: "host".into(),
            SupportedProtocols: vec![CurrentProtocolVersion.into()],
            Features: vec!["FolderWorkspaces".into()],
            Limits: json!({}),
        };
        let Address = |Meta: &ProtocolMeta| {
            let Stream = super::Client::DeviceEndpoint("computer", "Laptop", Meta).unwrap();
            Client.Url(&Stream).unwrap()
        };
        assert_eq!(Address(&Meta).query(), Some("Host=Laptop"));
        Meta.Features.push("DeviceRecall".into());
        assert_eq!(Address(&Meta).query(), Some("Host=Laptop&Recall=true"));
    }

    #[tokio::test]
    async fn QueryPairsAreEncodedIntoTheAddress() {
        let (_Directory, Path) = KeyFile();
        let Client = Client::New("http://127.0.0.1:8642", &Path).await.unwrap();
        let Endpoint = Operation::WorkflowActivities
            .Endpoint(&[
                ("SessionId", PathValue::Identifier("Session")),
                ("JobId", PathValue::Identifier("Job")),
            ])
            .unwrap()
            .With("StepPath", "batch/0/agent")
            .With("After", 3);
        assert_eq!(
            Client.Url(&Endpoint).unwrap().as_str(),
            "http://127.0.0.1:8642/Api/V3/Sessions/Session/Jobs/Job/Activities?StepPath=batch%2F0%2Fagent&After=3"
        );
        let Plain = Operation::ListSessions.Endpoint(&[]).unwrap();
        assert_eq!(
            Client.Url(&Plain).unwrap().as_str(),
            "http://127.0.0.1:8642/Api/V3/Sessions"
        );
    }
    #[cfg(unix)]
    #[tokio::test]
    async fn KeyFileReadableByOthersIsRefused() {
        use std::os::unix::fs::PermissionsExt;
        for Mode in [0o644, 0o640, 0o604, 0o660] {
            let (_Directory, Path) = KeyFile();
            std::fs::set_permissions(&Path, std::fs::Permissions::from_mode(Mode)).unwrap();
            assert_eq!(
                Code("http://127.0.0.1:8642", &Path).await.as_deref(),
                Some("File.KeyPermissions")
            );
        }
        let (_Directory, Path) = KeyFile();
        std::fs::set_permissions(&Path, std::fs::Permissions::from_mode(0o400)).unwrap();
        assert_eq!(Code("http://127.0.0.1:8642", &Path).await, None);
    }
}
