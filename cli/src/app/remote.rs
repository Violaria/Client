//! A project conversation on another computer, over SSH. The other computer needs no key: the
//! conversation there reaches the Host through this one, which adds the key to its requests.
use crate::{
    Locale,
    app::update,
    messages::Message as M,
    transport::{self, Failure, Result},
};
use hyper::{Request, Response, StatusCode, body::Incoming, header, service::service_fn};
use hyper_util::rt::TokioIo;
use std::{convert::Infallible, path::Path, process::Stdio, sync::Arc};
use tokio::{
    net::{TcpListener, TcpStream},
    process::Command,
};

/// The package of the computers this can open a conversation on.
const PLATFORM: &str = "linuxX64";
const SYSTEM: &str = "Linux x86_64";
/// Where a client is kept on the other computer.
const PLACE: &str = ".cache/armillary/clients";

fn fault(error: impl std::fmt::Display) -> Failure {
    Failure::new("project.ssh", error.to_string())
}
/// A word of a shell command.
fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}
/// A directory as the other shell finds it: under the home directory when it begins with `~`.
fn directory(path: &str) -> String {
    match path.strip_prefix('~') {
        Some("") => "\"$HOME\"".into(),
        Some(rest) if rest.starts_with('/') => format!("\"$HOME\"{}", quoted(rest)),
        _ => quoted(path),
    }
}
fn ssh(host: &str) -> Command {
    let mut command = Command::new("ssh");
    command
        .arg("-o")
        .arg("ConnectTimeout=15")
        .arg("--")
        .arg(host);
    command
}
/// Runs a command on the other computer with `input` on its standard input.
async fn run(host: &str, script: &str, input: &Path) -> Result<String> {
    let output = ssh(host)
        .arg(script)
        .stdin(std::fs::File::open(input).map_err(fault)?)
        .stderr(Stdio::inherit())
        .output()
        .await
        .map_err(fault)?;
    if !output.status.success() {
        return Err(fault(format!("ssh {host}: {}", output.status)));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub(super) struct Opening<'a> {
    pub host: &'a str,
    pub directory: &'a str,
    /// The words that follow `project open` there.
    pub options: Vec<String>,
}
pub(super) async fn open(
    opening: Opening<'_>,
    locale: &Locale,
    server: &str,
    keyFile: &Path,
) -> Result<()> {
    let host = opening.host;
    if host.is_empty() || host.starts_with('-') {
        return Err(fault("Expected the name of a computer"));
    }
    let token = format!(
        "{0}{1}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let staging = tempfile::tempdir().map_err(fault)?;
    let carried = staging.path().join("token");
    tokio::fs::write(&carried, &token).await.map_err(fault)?;
    crate::output::notice(locale.t(M::ProjectSshConnecting { host }));
    let offered = update::offered(server, PLATFORM).await?;
    let program = format!("{PLACE}/{:.16}/armillary", offered.program());
    let tokenFile = format!(".cache/armillary/ssh-{:.8}", uuid::Uuid::new_v4().simple());
    let probe = format!(
        "umask 077; mkdir -p {PLACE} && cat > {tokenFile} && uname -sm && if test -x {program}; then echo ready; fi"
    );
    let told = run(host, &probe, &carried).await?;
    let mut lines = told.lines().rev();
    let mut line = lines.next();
    let ready = line == Some("ready");
    if ready {
        line = lines.next();
    }
    if line != Some(SYSTEM) {
        return Err(Failure::new("project.sshSystem", told.trim().to_owned()));
    }
    if !ready {
        crate::output::notice(locale.t(M::ProjectSshCopying { host }));
        let package = offered.fetch(server, staging.path()).await?;
        // A program that is being copied is not yet one to run.
        let script = format!(
            "umask 077; d=$(dirname {program}) && mkdir -p \"$d\" && cat > \"$d/.new\" && chmod 700 \"$d/.new\" && mv \"$d/.new\" {program}"
        );
        run(host, &script, package.path()).await?;
    }
    let forward = Arc::new(Forward {
        base: transport::address(server)?,
        key: transport::readKey(keyFile).await?.trim().to_owned(),
        token,
        client: transport::streaming(server)?,
    });
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.map_err(fault)?;
    let here = listener.local_addr().map_err(fault)?.port();
    // High ports are seldom taken; ssh reports one that is.
    let there = 20000 + (uuid::Uuid::new_v4().as_u128() % 40000) as u16;
    let mut words = vec![
        "--lang".to_owned(),
        locale.language.to_owned(),
        "--server".into(),
        format!("http://127.0.0.1:{there}"),
        "project".into(),
        "open".into(),
    ];
    words.extend(opening.options);
    let words: Vec<_> = words.iter().map(|word| quoted(word)).collect();
    let script = format!(
        "cd && k=\"$PWD/{tokenFile}\" && p=\"$PWD/{program}\" && trap 'rm -f \"$k\"' EXIT && cd {} && ARMILLARY_KEY_FILE=\"$k\" \"$p\" {}",
        directory(opening.directory),
        words.join(" ")
    );
    let mut child = Command::new("ssh")
        .args([
            "-t",
            "-o",
            "ConnectTimeout=15",
            "-o",
            "ExitOnForwardFailure=yes",
        ])
        .arg("-R")
        .arg(format!("127.0.0.1:{there}:127.0.0.1:{here}"))
        .arg("--")
        .arg(host)
        .arg(format!("sh -c {}", quoted(&script)))
        .kill_on_drop(true)
        .spawn()
        .map_err(fault)?;
    let status = loop {
        tokio::select! {
            accepted = listener.accept() => {
                if let Ok((stream, _)) = accepted {
                    tokio::spawn(serve(stream, forward.clone()));
                }
            }
            status = child.wait() => break status.map_err(fault)?,
            // Ctrl+C belongs to the conversation on the other computer.
            _ = tokio::signal::ctrl_c() => {}
        }
    };
    if status.code() == Some(255) {
        return Err(fault(format!("ssh {host}: {status}")));
    }
    Ok(())
}

/// Passes requests that carry the token of this connection on to the Host, with the key.
struct Forward {
    base: reqwest::Url,
    key: String,
    token: String,
    client: reqwest::Client,
}
fn refusal(status: StatusCode) -> Response<reqwest::Body> {
    let mut response = Response::new(reqwest::Body::default());
    *response.status_mut() = status;
    response
}
impl Forward {
    async fn pass(&self, request: Request<Incoming>) -> Response<reqwest::Body> {
        let carried = request
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "));
        if carried != Some(&self.token) {
            return refusal(StatusCode::UNAUTHORIZED);
        }
        let path = match request.uri().path_and_query() {
            Some(path) => path.as_str(),
            None => "/",
        };
        let Ok(url) = self.base.join(path) else {
            return refusal(StatusCode::BAD_REQUEST);
        };
        if url.origin() != self.base.origin() {
            return refusal(StatusCode::BAD_REQUEST);
        }
        let method = request.method().clone();
        let mut headers = request.headers().clone();
        for name in [
            header::HOST,
            header::AUTHORIZATION,
            header::CONNECTION,
            header::TRANSFER_ENCODING,
        ] {
            headers.remove(name);
        }
        let sent = self
            .client
            .request(method, url)
            .headers(headers)
            .bearer_auth(&self.key)
            .body(reqwest::Body::wrap(request.into_body()))
            .send()
            .await;
        let Ok(mut answer) = sent else {
            return refusal(StatusCode::BAD_GATEWAY);
        };
        let mut headers = std::mem::take(answer.headers_mut());
        headers.remove(header::CONNECTION);
        headers.remove(header::TRANSFER_ENCODING);
        let status = answer.status();
        let mut response = Response::new(reqwest::Body::from(answer));
        *response.status_mut() = status;
        *response.headers_mut() = headers;
        response
    }
}
async fn serve(stream: TcpStream, forward: Arc<Forward>) {
    let service = service_fn(move |request| {
        let forward = forward.clone();
        async move { Ok::<_, Infallible>(forward.pass(request).await) }
    });
    // A connection the other side drops ends its request and no other.
    hyper::server::conn::http1::Builder::new()
        .serve_connection(TokioIo::new(stream), service)
        .await
        .ok();
}
