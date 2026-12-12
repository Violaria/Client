//! The terminal interface in a folder of another device, over SSH. The other device needs no key: the
//! client there reaches the Host through this one, which adds the key to its requests.
use crate::{
    App::Update,
    Locale,
    Messages::Message as M,
    Transport::{self, Failure, Result},
};
use hyper::{Request, Response, StatusCode, body::Incoming, header, service::service_fn};
use hyper_util::rt::TokioIo;
use std::{convert::Infallible, path::Path, process::Stdio, sync::Arc};
use tokio::{
    net::{TcpListener, TcpStream},
    process::Command,
};

/// The systems this can open a conversation on, as `uname -sm` names them,
/// and the package of each.
const Systems: [(&str, &str); 2] = [
    ("Linux x86_64", "LinuxX64"),
    ("Linux aarch64", "LinuxArm64"),
];
/// Where a client is kept on the other device.
const Place: &str = ".cache/armillary/clients";

fn Fault(Error: impl std::fmt::Display) -> Failure {
    Failure::New("Project.Ssh", Error.to_string())
}
/// A word of a shell command.
fn Quoted(Word: &str) -> String {
    format!("'{}'", Word.replace('\'', r"'\''"))
}
/// A directory as the other shell finds it: under the home directory when it begins with `~`.
fn Directory(Path: &str) -> String {
    match Path.strip_prefix('~') {
        Some("") => "\"$HOME\"".into(),
        Some(Rest) if Rest.starts_with('/') => format!("\"$HOME\"{}", Quoted(Rest)),
        _ => Quoted(Path),
    }
}
fn Ssh(Host: &str) -> Command {
    let mut Command = Command::new("ssh");
    Command
        .arg("-o")
        .arg("ConnectTimeout=15")
        .arg("--")
        .arg(Host);
    Command
}
/// Runs a command on the other device with `input` on its standard input.
async fn Run(Host: &str, Script: &str, Input: &Path) -> Result<String> {
    let Output = Ssh(Host)
        .arg(Script)
        .stdin(std::fs::File::open(Input).map_err(Fault)?)
        .stderr(Stdio::inherit())
        .output()
        .await
        .map_err(Fault)?;
    if !Output.status.success() {
        return Err(Fault(format!("ssh {Host}: {}", Output.status)));
    }
    Ok(String::from_utf8_lossy(&Output.stdout).into_owned())
}

pub(super) struct Opening<'a> {
    pub Host: &'a str,
    pub Directory: &'a str,
}
pub(super) async fn Open(
    Opening: Opening<'_>,
    Locale: &Locale,
    Server: &str,
    KeyFile: &Path,
) -> Result<()> {
    let Host = Opening.Host;
    if Host.is_empty() || Host.starts_with('-') {
        return Err(Fault("Expected the name of a device"));
    }
    let Token = format!(
        "{0}{1}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let Staging = tempfile::tempdir().map_err(Fault)?;
    let Carried = Staging.path().join("token");
    tokio::fs::write(&Carried, &Token).await.map_err(Fault)?;
    crate::Output::Notice(Locale.T(M::ProjectSshConnecting { Host }));
    let TokenFile = format!(".cache/armillary/ssh-{:.8}", uuid::Uuid::new_v4().simple());
    let Probe = format!("umask 077; mkdir -p {Place} && cat > {TokenFile} && uname -sm");
    let Told = Run(Host, &Probe, &Carried).await?;
    let Platform = Told
        .lines()
        .next_back()
        .and_then(|Line| Systems.iter().find(|(System, _)| *System == Line.trim()))
        .map(|(_, Platform)| *Platform)
        .ok_or_else(|| Failure::New("Project.SshSystem", Told.trim().to_owned()))?;
    let Offered = Update::FetchOffered(Server, Platform).await?;
    let Program = format!("{Place}/{:.16}/armillary", Offered.Program());
    let Nothing = Staging.path().join("empty");
    tokio::fs::write(&Nothing, b"").await.map_err(Fault)?;
    let Ready = Run(
        Host,
        &format!("if test -x {Program}; then echo ready; fi"),
        &Nothing,
    )
    .await?
    .lines()
    .next_back()
        == Some("ready");
    if !Ready {
        crate::Output::Notice(Locale.T(M::ProjectSshCopying { Host }));
        let Package = Offered.Fetch(Server, Staging.path()).await?;
        // A program that is being copied is not yet one to run.
        let Script = format!(
            "umask 077; d=$(dirname {Program}) && mkdir -p \"$d\" && cat > \"$d/.new\" && chmod 700 \"$d/.new\" && mv \"$d/.new\" {Program}"
        );
        Run(Host, &Script, Package.path()).await?;
    }
    let Forward = Arc::new(Forward {
        Base: Transport::Address(Server)?,
        Key: Transport::ReadKey(KeyFile).await?.trim().to_owned(),
        Token,
        Client: Transport::Streaming(Server)?,
    });
    let Listener = TcpListener::bind(("127.0.0.1", 0)).await.map_err(Fault)?;
    let Here = Listener.local_addr().map_err(Fault)?.port();
    // High ports are seldom taken; ssh reports one that is.
    let There = 20000 + (uuid::Uuid::new_v4().as_u128() % 40000) as u16;
    let Words = [
        "--Lang".to_owned(),
        Locale.Language.to_owned(),
        "--Server".into(),
        format!("http://127.0.0.1:{There}"),
    ];
    let Words: Vec<_> = Words.iter().map(|Word| Quoted(Word)).collect();
    let Script = format!(
        "cd && k=\"$PWD/{TokenFile}\" && p=\"$PWD/{Program}\" && trap 'rm -f \"$k\"' EXIT && cd {} && {BackgroundVariable}=Off ARMILLARY_KEY_FILE=\"$k\" \"$p\" {}",
        Directory(Opening.Directory),
        Words.join(" "),
        BackgroundVariable = super::Device::BackgroundVariable,
    );
    let mut Child = Command::new("ssh")
        .args([
            "-t",
            "-o",
            "ConnectTimeout=15",
            "-o",
            "ExitOnForwardFailure=yes",
        ])
        .arg("-R")
        .arg(format!("127.0.0.1:{There}:127.0.0.1:{Here}"))
        .arg("--")
        .arg(Host)
        .arg(format!("sh -c {}", Quoted(&Script)))
        .kill_on_drop(true)
        .spawn()
        .map_err(Fault)?;
    let Status = loop {
        tokio::select! {
            Accepted = Listener.accept() => {
                if let Ok((Stream, _)) = Accepted {
                    tokio::spawn(Serve(Stream, Forward.clone()));
                }
            }
            Status = Child.wait() => break Status.map_err(Fault)?,
            // Ctrl+C belongs to the conversation on the other device.
            _ = tokio::signal::ctrl_c() => {}
        }
    };
    if Status.code() == Some(255) {
        return Err(Fault(format!("ssh {Host}: {Status}")));
    }
    Ok(())
}

/// Passes requests that carry the token of this connection on to the Host, with the key.
struct Forward {
    Base: reqwest::Url,
    Key: String,
    Token: String,
    Client: reqwest::Client,
}
fn Refusal(Status: StatusCode) -> Response<reqwest::Body> {
    let mut Response = Response::new(reqwest::Body::default());
    *Response.status_mut() = Status;
    Response
}
impl Forward {
    async fn Pass(&self, Request: Request<Incoming>) -> Response<reqwest::Body> {
        let Carried = Request
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|Value| Value.to_str().ok())
            .and_then(|Value| Value.strip_prefix("Bearer "));
        if Carried != Some(&self.Token) {
            return Refusal(StatusCode::UNAUTHORIZED);
        }
        let Path = match Request.uri().path_and_query() {
            Some(Path) => Path.as_str(),
            None => "/",
        };
        let Ok(Url) = self.Base.join(Path) else {
            return Refusal(StatusCode::BAD_REQUEST);
        };
        if Url.origin() != self.Base.origin() {
            return Refusal(StatusCode::BAD_REQUEST);
        }
        let Method = Request.method().clone();
        let mut Headers = Request.headers().clone();
        for Name in [
            header::HOST,
            header::AUTHORIZATION,
            header::CONNECTION,
            header::TRANSFER_ENCODING,
        ] {
            Headers.remove(Name);
        }
        let Sent = self
            .Client
            .request(Method, Url)
            .headers(Headers)
            .bearer_auth(&self.Key)
            .body(reqwest::Body::wrap(Request.into_body()))
            .send()
            .await;
        let Ok(mut Answer) = Sent else {
            return Refusal(StatusCode::BAD_GATEWAY);
        };
        let mut Headers = std::mem::take(Answer.headers_mut());
        Headers.remove(header::CONNECTION);
        Headers.remove(header::TRANSFER_ENCODING);
        let Status = Answer.status();
        let mut Response = Response::new(reqwest::Body::from(Answer));
        *Response.status_mut() = Status;
        *Response.headers_mut() = Headers;
        Response
    }
}
async fn Serve(Stream: TcpStream, Forward: Arc<Forward>) {
    let Service = service_fn(move |Request| {
        let Forward = Forward.clone();
        async move { Ok::<_, Infallible>(Forward.Pass(Request).await) }
    });
    // A connection the other side drops ends its request and no other.
    hyper::server::conn::http1::Builder::new()
        .serve_connection(TokioIo::new(Stream), Service)
        .await
        .ok();
}
