use crate::Registry::{Endpoint, Operation, PathValue};
use ArmillaryProtocol::{
    ErrorInfo, Event, FaultClass, HeaderArtifactSession, HeaderContentSha256,
    HeaderIdempotencyKey, HeaderIfMatch, LimitArtifactBytes, LimitEventFrameBytes,
    ProtocolHeader, CurrentProtocolVersion, ProtocolMeta, ClassifyFault, ValidateDocument,
};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};
/// Length of a SHA-256 digest written in hexadecimal.
const SHA256_HEX_LENGTH: usize = 64;
#[derive(Debug, Clone)]
pub struct Failure {
    pub code: String,
    /// The class the registry gives the code, or the one the Host sent with it.
    pub class: FaultClass,
    pub details: String,
    pub params: Box<Value>,
    pub rejected: bool,
}
impl Failure {
    pub fn new(code: &str, details: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            class: ClassifyFault(code),
            details: details.into(),
            params: Box::new(json!({})),
            rejected: false,
        }
    }
    /// A Host that lacks what a request needs. The request was not sent, so
    /// it is known to be refused.
    pub fn unsupported(code: &str, details: impl Into<String>) -> Self {
        Self {
            class: FaultClass::Unsupported,
            rejected: true,
            ..Self::new(code, details)
        }
    }
    /// Whether the fault is a connection to the server that failed or went silent.
    pub fn disconnected(&self) -> bool {
        CONNECTION_FAULTS.contains(&self.code.as_str())
    }
}
/// The codes of a connection that could not be made or kept. The client
/// raises them itself; no Host sends them.
pub const CONNECTION_FAULTS: &[&str] = &[
    "connection.client",
    "connection.failed",
    "connection.idle",
    "connection.stream",
    "connection.task",
];
pub type Result<T> = std::result::Result<T, Failure>;
async fn boundedJson(mut response: reqwest::Response, limit: u64) -> Result<Value> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| Failure::new("connection.failed", "Response interrupted"))?
    {
        if bytes.len() as u64 + chunk.len() as u64 > limit {
            return Err(Failure::new(
                "protocol.invalid",
                "Response exceeds its byte limit",
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    tokio::task::spawn_blocking(move || {
        serde_json::from_slice(&bytes)
            .map_err(|_| Failure::new("protocol.invalid", "Server returned invalid JSON"))
    })
    .await
    .map_err(|error| Failure::new("connection.task", error.to_string()))?
}
#[derive(Clone)]
pub struct Client {
    client: reqwest::Client,
    base: reqwest::Url,
    key: String,
}
impl Client {
    /// A client of `server` that sends the key stored in `keyFile`.
    pub async fn new(server: &str, keyFile: &Path) -> Result<Self> {
        // The channel is settled before the key is read.
        channel(server)?;
        let key = readKey(keyFile).await?;
        Self::withKey(server, key.trim())
    }
    /// A client of `server` that sends `key`.
    pub fn withKey(server: &str, key: &str) -> Result<Self> {
        Ok(Self {
            client: streaming(server)?,
            base: address(server)?,
            key: key.into(),
        })
    }
    /// The address of an endpoint on the selected server, with its query pairs encoded.
    fn url(&self, endpoint: &Endpoint) -> Result<reqwest::Url> {
        let mut url = self
            .base
            .join(&endpoint.path)
            .map_err(|_| Failure::new("argument.path", "Invalid API path"))?;
        if url.origin() != self.base.origin() {
            return Err(Failure::new(
                "argument.path",
                "API path must stay on the selected server",
            ));
        }
        if !endpoint.query.is_empty() {
            url.query_pairs_mut().extend_pairs(&endpoint.query);
        }
        Ok(url)
    }
    fn request(&self, endpoint: &Endpoint) -> Result<reqwest::RequestBuilder> {
        Ok(self
            .client
            .request(endpoint.method.clone(), self.url(endpoint)?)
            .bearer_auth(&self.key)
            .header(ProtocolHeader, CurrentProtocolVersion))
    }
    pub async fn discover(&self) -> Result<ProtocolMeta> {
        let value = self
            .json(&Operation::Discover.endpoint(&[])?, None, None, None)
            .await?;
        ValidateDocument("ProtocolMeta", &value)
            .map_err(|error| Failure::new("protocol.invalid", error))?;
        let meta: ProtocolMeta = serde_json::from_value(value)
            .map_err(|error| Failure::new("protocol.invalid", error.to_string()))?;
        if !meta
            .supportedProtocols
            .iter()
            .any(|version| version == CurrentProtocolVersion)
        {
            return Err(Failure::new(
                "protocol.unsupportedVersion",
                "Server does not support this client protocol",
            ));
        }
        Ok(meta)
    }
    pub async fn json(
        &self,
        endpoint: &Endpoint,
        body: Option<Value>,
        key: Option<&str>,
        expected: Option<u64>,
    ) -> Result<Value> {
        let mut request = self.request(endpoint)?.timeout(Duration::from_secs(30));
        if let Some(body) = body {
            request = request.json(&body);
        }
        if let Some(key) = key {
            request = request.header(HeaderIdempotencyKey, key);
        }
        if let Some(expected) = expected {
            request = request.header(HeaderIfMatch, expected.to_string());
        }
        let response = request.send().await.map_err(|_| {
            Failure::new("connection.failed", "Server request could not be completed")
        })?;
        let status = response.status();
        let success = status.is_success();
        let limit = match endpoint.response {
            Some("JobObservation") => Some(ArmillaryProtocol::LimitJobObservationBytes),
            Some("JobInteractionReceipt") => Some(
                ArmillaryProtocol::LimitJobObservationBytes
                    + ArmillaryProtocol::LimitJobInteractionBytes,
            ),
            _ => None,
        };
        let value = if let Some(limit) = limit {
            boundedJson(response, limit).await?
        } else {
            response
                .json::<Value>()
                .await
                .map_err(|_| Failure::new("protocol.invalid", "Server returned invalid JSON"))?
        };
        if !success {
            return Err(fromWire(&value, status.is_client_error()));
        }
        Ok(value)
    }
    pub async fn events(&self, session: &str, after: u64) -> Result<reqwest::Response> {
        let endpoint = Operation::SessionEvents
            .endpoint(&[("sessionId", PathValue::Identifier(session))])?
            .with("after", after);
        self.stream(&endpoint).await
    }
    /// The event stream of one model call after a status sequence.
    pub async fn callEvents(&self, call: &str, after: u64) -> Result<reqwest::Response> {
        let endpoint = Operation::ModelCallEvents
            .endpoint(&[("callId", PathValue::Identifier(call))])?
            .with("after", after);
        self.stream(&endpoint).await
    }
    /// The attention event stream after a sequence.
    pub async fn attentionEvents(&self, after: u64) -> Result<reqwest::Response> {
        let endpoint = Operation::AttentionEvents
            .endpoint(&[])?
            .with("after", after);
        self.stream(&endpoint).await
    }
    /// The stream of the calls this computer is to run.
    pub async fn computerCalls(&self, computer: &str) -> Result<reqwest::Response> {
        let endpoint = Operation::ComputerCalls
            .endpoint(&[("computerId", PathValue::Identifier(computer))])?;
        self.stream(&endpoint).await
    }
    async fn stream(&self, endpoint: &Endpoint) -> Result<reqwest::Response> {
        let response = self
            .request(endpoint)?
            .send()
            .await
            .map_err(|_| Failure::new("connection.failed", "Could not open event stream"))?;
        if !response.status().is_success() {
            let value = response
                .json::<Value>()
                .await
                .map_err(|_| Failure::new("protocol.invalid", "Invalid event stream error"))?;
            return Err(fromWire(&value, false));
        }
        Ok(response)
    }
    pub async fn importSessionAttachment(
        &self,
        session: &str,
        bytes: Vec<u8>,
    ) -> Result<ArmillaryProtocol::ArtifactRef> {
        use sha2::{Digest, Sha256};
        let endpoint = Operation::ImportSessionAttachment
            .endpoint(&[("sessionId", PathValue::Identifier(session))])?;
        let hash = format!("{:x}", Sha256::digest(&bytes));
        let size = bytes.len().to_string();
        let response = self
            .request(&endpoint)?
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            .body(bytes)
            .timeout(Duration::from_secs(30))
            .send()
            .await
            .map_err(|_| Failure::new("connection.failed", "Could not import media attachment"))?;
        let status = response.status();
        let value = boundedJson(response, ArmillaryProtocol::LimitRequestBytes).await?;
        if !status.is_success() {
            return Err(fromWire(&value, status.is_client_error()));
        }
        ValidateDocument("ArtifactRef", &value)
            .map_err(|reason| Failure::new("protocol.invalid", reason))?;
        let artifact: ArmillaryProtocol::ArtifactRef = serde_json::from_value(value)
            .map_err(|reason| Failure::new("protocol.invalid", reason.to_string()))?;
        if artifact.owner.kind != "session"
            || artifact.owner.id != session
            || artifact.size != size
            || artifact.sha256 != hash
            || !matches!(
                (
                    artifact.mediaType.as_str(),
                    artifact.metadata["kind"].as_str()
                ),
                ("image/png" | "image/jpeg", Some("imageAttachment"))
                    | ("audio/wav", Some("audioAttachment"))
            )
        {
            return Err(Failure::new(
                "artifact.identity",
                "Media attachment receipt differs from the submitted file",
            ));
        }
        Ok(artifact)
    }
    pub async fn artifact(&self, session: &str, id: &str) -> Result<Vec<u8>> {
        use sha2::{Digest, Sha256};
        let endpoint = Operation::GetArtifact
            .endpoint(&[("artifactId", PathValue::Identifier(id))])?
            .with("sessionId", segment(session)?);
        let mut response = self
            .request(&endpoint)?
            .timeout(Duration::from_secs(30))
            .send()
            .await
            .map_err(|_| Failure::new("connection.failed", "Could not download artifact"))?;
        if !response.status().is_success() {
            let value = response
                .json::<Value>()
                .await
                .map_err(|_| Failure::new("protocol.invalid", "Invalid artifact error"))?;
            return Err(fromWire(&value, false));
        }
        let identity = || Failure::new("artifact.identity", "Artifact response identity differs");
        let hash = response
            .headers()
            .get(HeaderContentSha256)
            .and_then(|header| header.to_str().ok())
            .filter(|hash| hash.len() == SHA256_HEX_LENGTH)
            .ok_or_else(identity)?
            .to_string();
        if response
            .headers()
            .get(HeaderArtifactSession)
            .and_then(|header| header.to_str().ok())
            != Some(session)
        {
            return Err(identity());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| Failure::new("connection.failed", "Artifact download interrupted"))?
        {
            if (bytes.len() + chunk.len()) as u64 > LimitArtifactBytes {
                return Err(Failure::new(
                    "artifact.limit",
                    "Artifact exceeds 32 MiB export limit",
                ));
            }
            bytes.extend_from_slice(&chunk);
        }
        if format!("{:x}", Sha256::digest(&bytes)) != hash {
            return Err(Failure::new("artifact.hash", "Artifact checksum differs"));
        }
        Ok(bytes)
    }
}
/// A file the server publishes beside its console. The key is not sent.
pub async fn published(server: &str, path: &str) -> Result<reqwest::Response> {
    let (base, local) = channel(server)?;
    let url = base
        .join(path)
        .map_err(|_| Failure::new("argument.path", "Invalid path"))?;
    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .read_timeout(Duration::from_secs(30));
    if local {
        builder = builder.no_proxy();
    }
    let response = builder
        .build()
        .map_err(|_| Failure::new("connection.client", "Could not initialize transport"))?
        .get(url)
        .send()
        .await
        .map_err(|_| Failure::new("connection.failed", "Server request could not be completed"))?;
    match response.status() {
        status if status.is_success() => Ok(response),
        reqwest::StatusCode::NOT_FOUND => Err(Failure::new("client.updateAbsent", path)),
        status => Err(Failure::new("connection.failed", status.to_string())),
    }
}
/// An HTTP client for requests to a server that may last.
pub fn streaming(server: &str) -> Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5));
    if channel(server)?.1 {
        builder = builder.no_proxy();
    }
    builder
        .build()
        .map_err(|_| Failure::new("connection.client", "Could not initialize transport"))
}
/// The address of a server.
pub fn address(server: &str) -> Result<reqwest::Url> {
    Ok(channel(server)?.0)
}
/// The address of a server and whether it is on this machine. Every request
/// carries the key, so a key is sent only over TLS or to a loopback address.
fn channel(server: &str) -> Result<(reqwest::Url, bool)> {
    let base = reqwest::Url::parse(server)
        .map_err(|_| Failure::new("argument.server", "Invalid server URL"))?;
    if !["http", "https"].contains(&base.scheme())
        || !base.username().is_empty()
        || base.password().is_some()
        || base.query().is_some()
        || base.fragment().is_some()
    {
        return Err(Failure::new(
            "argument.server",
            "Server URL must not contain credentials, query or fragment",
        ));
    }
    // A URL writes an IPv6 host in brackets.
    let local = base.host_str().is_some_and(|host| {
        host == "localhost"
            || host
                .trim_start_matches('[')
                .trim_end_matches(']')
                .parse::<std::net::IpAddr>()
                .is_ok_and(|address| address.is_loopback())
    });
    if base.scheme() == "http" && !local {
        return Err(Failure::new(
            "argument.insecureServer",
            "The key is not sent over HTTP to a non-loopback address",
        ));
    }
    Ok((base, local))
}
/// The key file is a credential: it is accepted only while no one but its
/// owner can read or write it.
pub async fn readKey(path: &Path) -> Result<String> {
    let unavailable = || Failure::new("file.key", "Key file is unavailable");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let metadata = tokio::fs::metadata(path).await.map_err(|_| unavailable())?;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(Failure::new(
                "file.keyPermissions",
                "Key file must have mode 0600",
            ));
        }
    }
    tokio::fs::read_to_string(path)
        .await
        .map_err(|_| unavailable())
}
pub fn segment(value: &str) -> Result<&str> {
    if value.is_empty()
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
        || value == "."
        || value == ".."
    {
        return Err(Failure::new("argument.identifier", "Invalid identifier"));
    }
    Ok(value)
}
/// The failure a response body reports. `rejected` says whether the status
/// settles that the request was refused; a body without a structured error
/// settles nothing and is itself a protocol fault.
fn fromWire(value: &Value, rejected: bool) -> Failure {
    match serde_json::from_value::<ErrorInfo>(value["error"].clone()) {
        Ok(error) => Failure {
            code: error.code,
            class: error.class,
            details: error.message,
            params: Box::new(error.params),
            rejected,
        },
        Err(_) => Failure::new("protocol.invalid", "Invalid structured error"),
    }
}

pub struct Projection {
    pub session: String,
    pub cursor: u64,
}
impl Projection {
    pub fn accept(&mut self, event: &Event) -> Result<bool> {
        let Some(Next) = self.NextCursor(event)? else { return Ok(false); };
        self.cursor = Next;
        Ok(true)
    }
    pub(crate) fn NextCursor(&self, event: &Event) -> Result<Option<u64>> {
        if event.sessionId != self.session {
            return Err(Failure::new(
                "events.session",
                "Event belongs to another session",
            ));
        }
        let sequence = event
            .sequence
            .parse::<u64>()
            .map_err(|_| Failure::new("events.sequence", "Invalid event sequence"))?;
        if event.eventId != format!("{}:{sequence}", self.session) {
            return Err(Failure::new(
                "events.id",
                "Event ID disagrees with sequence",
            ));
        }
        if sequence <= self.cursor {
            return Ok(None);
        }
        if self.cursor.checked_add(1) != Some(sequence) {
            return Err(Failure::new(
                "events.gap",
                "Event gap requires a snapshot reload",
            ));
        }
        if !knownEvent(&event.r#type) {
            return Err(Failure::new(
                "protocol.criticalEvent",
                "Unknown critical event",
            ));
        }
        Ok(Some(sequence))
    }
}
pub fn knownEvent(kind: &str) -> bool {
    [
        "session.state",
        "session.settings",
        "session.approvalMode",
        "run.accepted",
        "run.state",
        "message.committed",
        "tool.intent",
        "tool.result",
        "approval.requested",
        "approval.decided",
        "checkpoint.saved",
        "model.text",
        "model.reasoning",
        "model.usage",
    ]
    .contains(&kind)
        || kind.starts_with("extension.")
}
/// One server-sent event: its type, its ID and its JSON data.
pub struct Frame {
    pub kind: String,
    pub id: String,
    pub data: Value,
}
/// Splits a server-sent event stream into frames. A `protocol.error` frame
/// ends the stream with the fault it names.
#[derive(Default)]
pub struct FrameDecoder {
    pending: Vec<u8>,
    data: Vec<String>,
    eventType: String,
    eventId: String,
}
impl FrameDecoder {
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<Frame>> {
        self.pending.extend_from_slice(bytes);
        let mut frames = Vec::new();
        while let Some(end) = self.pending.iter().position(|byte| *byte == b'\n') {
            let raw: Vec<_> = self.pending.drain(..=end).collect();
            let line = std::str::from_utf8(&raw)
                .map_err(|_| Failure::new("protocol.utf8", "Invalid UTF-8 event stream"))?
                .trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                if !self.data.is_empty() {
                    let raw = self.data.join("\n");
                    self.data.clear();
                    let data: Value = serde_json::from_str(&raw)
                        .map_err(|_| Failure::new("protocol.json", "Invalid event JSON"))?;
                    if self.eventType == "protocol.error" {
                        // The Host ends a stream with the code of the fault that ended it.
                        let code = data["code"].as_str().ok_or_else(|| {
                            Failure::new("protocol.invalid", "Stream fault carries no code")
                        })?;
                        return Err(Failure::new(
                            code,
                            "Event stream requires resynchronization",
                        ));
                    }
                    frames.push(Frame {
                        kind: std::mem::take(&mut self.eventType),
                        id: std::mem::take(&mut self.eventId),
                        data,
                    });
                }
                self.eventType.clear();
                self.eventId.clear();
            } else if let Some(value) = line.strip_prefix("data:") {
                // Server-sent events allow one optional space after the field name.
                self.data
                    .push(value.strip_prefix(' ').unwrap_or(value).into());
            } else if let Some(value) = line.strip_prefix("event:") {
                self.eventType = value.trim().into();
            } else if let Some(value) = line.strip_prefix("id:") {
                self.eventId = value.trim().into();
            }
            if self.data.iter().map(String::len).sum::<usize>() as u64 > LimitEventFrameBytes {
                return Err(Failure::new(
                    "protocol.limit",
                    "Event frame exceeds size limit",
                ));
            }
        }
        if self.pending.len() as u64 > LimitEventFrameBytes {
            return Err(Failure::new(
                "protocol.limit",
                "Event line exceeds size limit",
            ));
        }
        Ok(frames)
    }
}
/// Decodes a Session's event stream.
#[derive(Default)]
pub struct SseDecoder {
    frames: FrameDecoder,
}
impl SseDecoder {
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<Event>> {
        let mut events = Vec::new();
        for frame in self.frames.push(bytes)? {
            ValidateDocument("Event", &frame.data)
                .map_err(|error| Failure::new("protocol.invalid", error))?;
            let event: Event = serde_json::from_value(frame.data)
                .map_err(|error| Failure::new("protocol.invalid", error.to_string()))?;
            if frame.id != event.eventId {
                return Err(Failure::new("events.id", "SSE ID disagrees with payload"));
            }
            events.push(event);
        }
        Ok(events)
    }
}
/// Decodes the attention event stream; an event's SSE id is its sequence.
#[derive(Default)]
pub struct AttentionDecoder {
    frames: FrameDecoder,
}
impl AttentionDecoder {
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<ArmillaryProtocol::AttentionEvent>> {
        let mut events = Vec::new();
        for frame in self.frames.push(bytes)? {
            ValidateDocument("AttentionEvent", &frame.data)
                .map_err(|error| Failure::new("protocol.invalid", error))?;
            let event: ArmillaryProtocol::AttentionEvent = serde_json::from_value(frame.data)
                .map_err(|error| Failure::new("protocol.invalid", error.to_string()))?;
            if frame.id != event.sequence {
                return Err(Failure::new("events.id", "SSE ID disagrees with payload"));
            }
            events.push(event);
        }
        Ok(events)
    }
}
/// Decodes the event stream of one model call. Status events carry the ID
/// `call:sequence`; live output deltas carry none.
pub struct CallDecoder {
    call: String,
    frames: FrameDecoder,
}
impl CallDecoder {
    pub fn new(call: &str) -> Self {
        Self {
            call: call.into(),
            frames: FrameDecoder::default(),
        }
    }
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<ArmillaryProtocol::ModelCallEvent>> {
        let mut events = Vec::new();
        for frame in self.frames.push(bytes)? {
            ValidateDocument("ModelCallEvent", &frame.data)
                .map_err(|error| Failure::new("protocol.invalid", error))?;
            let event: ArmillaryProtocol::ModelCallEvent = serde_json::from_value(frame.data)
                .map_err(|error| Failure::new("protocol.invalid", error.to_string()))?;
            let expected = if event.kind == "output.delta" {
                String::new()
            } else {
                format!("{}:{}", self.call, event.sequence)
            };
            if frame.id != expected {
                return Err(Failure::new("events.id", "SSE ID disagrees with payload"));
            }
            events.push(event);
        }
        Ok(events)
    }
}

/// A replacement snapshot must belong to the observer before its cursor is trusted.
pub fn validateSnapshot(value: &Value, session: &str) -> Result<u64> {
    let invalid = |message: &str| Failure::new("protocol.identity", message);
    ValidateDocument("SessionView", &value["session"])
        .map_err(|error| Failure::new("protocol.invalid", error))?;
    if value["session"]["id"] != session || value["cursor"] != value["session"]["cursor"] {
        return Err(invalid("Snapshot identity disagrees"));
    }
    let cursor = value["cursor"]
        .as_str()
        .and_then(|text| text.parse::<u64>().ok())
        .ok_or_else(|| invalid("Invalid snapshot cursor"))?;
    for (field, schema) in [
        ("messages", "Message"),
        ("runs", "RunView"),
        ("approvals", "ApprovalView"),
    ] {
        for item in value[field]
            .as_array()
            .ok_or_else(|| invalid("Invalid snapshot collection"))?
        {
            ValidateDocument(schema, item).map_err(|error| Failure::new("protocol.invalid", error))?;
            if field == "runs" && item["sessionId"] != session {
                return Err(invalid("Run belongs to another session"));
            }
        }
    }
    if let Some(context) = value.get("sourceMemoryContext") {
        ValidateDocument("SourceMemoryContext", context)
            .map_err(|error| Failure::new("protocol.invalid", error))?;
        if context["sessionId"] != session
            || context.get("execution").is_some()
            || !value["runs"]
                .as_array()
                .is_some_and(|runs| runs.iter().any(|run| run["id"] == context["runId"]))
        {
            return Err(Failure::new(
                "protocol.identity",
                "Source context belongs to another Session or Run",
            ));
        }
    }
    if let Some(memory) = value.get("memoryContext") {
        ValidateDocument("MemoryContext", memory)
            .map_err(|error| Failure::new("protocol.invalid", error))?;
        if memory["sessionId"] != session
            || !value["runs"]
                .as_array()
                .expect("validated")
                .iter()
                .any(|run| run["id"] == memory["runId"])
        {
            return Err(invalid("Memory context belongs to another Session or Run"));
        }
    }
    if let Some(checkpoint) = value.get("compaction") {
        ValidateDocument("ContextCompaction", checkpoint)
            .map_err(|error| Failure::new("protocol.invalid", error))?;
        if checkpoint["sessionId"] != session {
            return Err(invalid("Compaction belongs to another session"));
        }
    }
    if let Some(state) = value.get("automaticCompaction") {
        ValidateDocument("AutomaticCompactionState", state)
            .map_err(|error| Failure::new("protocol.invalid", error))?;
        if state["lastAttempt"]["sessionId"] != session {
            return Err(invalid("Automatic attempt belongs to another session"));
        }
    }
    if let Some(measurement) = value.get("contextMeasurement") {
        ValidateDocument("ContextMeasurement", measurement)
            .map_err(|error| Failure::new("protocol.invalid", error))?;
    }
    if let Some(jobs) = value.get("jobs") {
        for job in jobs
            .as_array()
            .ok_or_else(|| invalid("Invalid job collection"))?
        {
            ValidateDocument("JobSummary", job).map_err(|error| Failure::new("protocol.invalid", error))?;
            if job["sessionId"] != session {
                return Err(invalid("Job belongs to another Session"));
            }
        }
    }
    Ok(cursor)
}

#[cfg(test)]
mod WireTests {
    use super::*;
    #[test]
    fn settingsEventsAdvanceTheProjection() {
        let event: Event = serde_json::from_value(json!({"protocolVersion":"2.0","sessionId":"s","sequence":"2","eventId":"s:2","type":"session.settings",
            "payload":{"revision":1,"controls":{"temperature":0.4},"instructionsMode":"append"}})).unwrap();
        let mut projection = Projection {
            session: "s".into(),
            cursor: 1,
        };
        assert!(projection.accept(&event).unwrap());
        assert_eq!(projection.cursor, 2);
    }
    #[test]
    fn wireFailuresCarryTheClassTheHostSent() {
        let body = json!({"error":{"code":"research.scope","class":"forbidden","message":"Outside scope","params":{"host":"example"},"requestId":"request","retryable":false}});
        let failure = fromWire(&body, true);
        assert_eq!(failure.code, "research.scope");
        assert_eq!(failure.class, FaultClass::Forbidden);
        assert_eq!(failure.details, "Outside scope");
        assert_eq!(*failure.params, json!({"host":"example"}));
        assert!(failure.rejected);
        assert_eq!(
            Failure::new("workspace.notAuthorized", "").class,
            FaultClass::Forbidden
        );
        // A body without a structured error settles nothing about the request.
        for body in [
            json!({}),
            json!({"error":{"code":"research.scope","message":"Outside scope"}}),
            json!({"error":"text"}),
        ] {
            let failure = fromWire(&body, true);
            assert_eq!(failure.code, "protocol.invalid");
            assert!(!failure.rejected);
        }
    }
}

#[cfg(test)]
mod CredentialTests {
    use super::*;
    fn keyFile() -> (tempfile::TempDir, std::path::PathBuf) {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("key");
        crate::Durable::ReplaceFile(&path, b"fixture").unwrap();
        (directory, path)
    }
    async fn code(server: &str, path: &Path) -> Option<String> {
        Client::new(server, path)
            .await
            .err()
            .map(|failure| failure.code)
    }
    #[tokio::test]
    async fn keyIsRefusedOverHttpToANonLoopbackAddress() {
        let (_directory, path) = keyFile();
        for server in [
            "http://armillary.example",
            "http://192.168.10.100:8642",
            "http://[2001:db8::1]:8642",
            "http://localhost.example",
        ] {
            assert_eq!(
                code(server, &path).await.as_deref(),
                Some("argument.insecureServer"),
                "{server}"
            );
        }
        for server in [
            "https://armillary.example",
            "http://127.0.0.1:8642",
            "http://[::1]:8642",
            "http://localhost:8642",
        ] {
            assert_eq!(code(server, &path).await, None, "{server}");
        }
    }
    #[tokio::test]
    async fn queryPairsAreEncodedIntoTheAddress() {
        let (_directory, path) = keyFile();
        let client = Client::new("http://127.0.0.1:8642", &path).await.unwrap();
        let endpoint = Operation::WorkflowActivities
            .endpoint(&[
                ("sessionId", PathValue::Identifier("session")),
                ("jobId", PathValue::Identifier("job")),
            ])
            .unwrap()
            .with("stepPath", "batch/0/agent")
            .with("after", 3);
        assert_eq!(
            client.url(&endpoint).unwrap().as_str(),
            "http://127.0.0.1:8642/api/v2/sessions/session/jobs/job/activities?stepPath=batch%2F0%2Fagent&after=3"
        );
        let plain = Operation::ListSessions.endpoint(&[]).unwrap();
        assert_eq!(
            client.url(&plain).unwrap().as_str(),
            "http://127.0.0.1:8642/api/v2/sessions"
        );
    }
    #[cfg(unix)]
    #[tokio::test]
    async fn keyFileReadableByOthersIsRefused() {
        use std::os::unix::fs::PermissionsExt;
        for mode in [0o644, 0o640, 0o604, 0o660] {
            let (_directory, path) = keyFile();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
            assert_eq!(
                code("http://127.0.0.1:8642", &path).await.as_deref(),
                Some("file.keyPermissions")
            );
        }
        let (_directory, path) = keyFile();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o400)).unwrap();
        assert_eq!(code("http://127.0.0.1:8642", &path).await, None);
    }
}
