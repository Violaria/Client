//! The enterprise identity with which the Host signs in to MCP servers. Signing in asks the
//! identity provider for an ID token in the browser and keeps it in a private file, which the
//! Host reads as a secret.
use super::{
    commands::IdentityOperation,
    state::{Settings, saveSettings},
};
use crate::{
    Locale,
    messages::Message as M,
    output,
    present::{Detail, Text},
    transport::{Failure, Result},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use clap::ArgMatches;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

/// How long signing in may take in the browser.
const WAIT: Duration = Duration::from_secs(300);

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Identity {
    issuer: String,
    clientId: String,
    /// The private file that receives the ID token.
    file: PathBuf,
    /// The private file that holds the client's password.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    passwordFile: Option<String>,
    /// The port the browser returns to; any free one when the provider takes any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    port: Option<u16>,
}
fn fault(error: impl std::fmt::Display) -> Failure {
    Failure::new("identity.login", error.to_string())
}

pub(super) async fn execute(
    operation: IdentityOperation,
    arguments: &ArgMatches,
    locale: &Locale,
    settings: &mut Settings,
    jsonMode: bool,
) -> Result<()> {
    let named = |name: &str| arguments.get_one::<String>(name).cloned();
    if operation == IdentityOperation::Setup {
        let issuer = super::arguments::value(arguments, "issuer")?.to_owned();
        safe(&issuer)?;
        let file = super::arguments::value(arguments, "file")?;
        let port = match named("port") {
            Some(port) => Some(
                port.parse()
                    .map_err(|_| Failure::new("argument.port", port.clone()))?,
            ),
            None => None,
        };
        settings.mcpIdentity = Some(Identity {
            issuer,
            clientId: super::arguments::value(arguments, "clientId")?.to_owned(),
            file: std::path::absolute(file).map_err(fault)?,
            passwordFile: named("passwordFile"),
            port,
        });
        return saveSettings(settings);
    }
    let identity = settings
        .mcpIdentity
        .clone()
        .ok_or_else(|| Failure::new("identity.unset", "Run mcp setup first"))?;
    match operation {
        IdentityOperation::Setup => Ok(()),
        IdentityOperation::Login => {
            let claims = login(&identity, locale).await?;
            show(&identity, Some(&claims), locale, jsonMode);
            Ok(())
        }
        IdentityOperation::Show => {
            let claims = match std::fs::read_to_string(&identity.file) {
                Ok(token) => Some(read(token.trim())?),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => return Err(fault(error)),
            };
            show(&identity, claims.as_ref(), locale, jsonMode);
            Ok(())
        }
        IdentityOperation::Clear => {
            match std::fs::remove_file(&identity.file) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(fault(error));
                }
                _ => {}
            }
            settings.mcpIdentity = None;
            saveSettings(settings)
        }
    }
}
fn show(identity: &Identity, claims: Option<&Value>, locale: &Locale, jsonMode: bool) {
    let expires = claims.and_then(|claims| claims["exp"].as_u64());
    if jsonMode {
        output::line(
            json!({"issuer":identity.issuer,"clientId":identity.clientId,
            "file":identity.file,"expiresAtUnixMs":expires.map(|seconds| seconds * 1000)}),
        );
        return;
    }
    let mut detail = Detail::default();
    detail
        .text(locale.t(M::IdentityIssuer), &identity.issuer)
        .text(locale.t(M::IdentityClientId), &identity.clientId)
        .text(
            locale.t(M::IdentityFile),
            identity.file.display().to_string(),
        );
    let time = expires
        .and_then(|seconds| i64::try_from(seconds).ok())
        .and_then(|seconds| time::OffsetDateTime::from_unix_timestamp(seconds).ok());
    if let Some(time) = time {
        detail.text(locale.t(M::IdentityExpires), time.to_string());
    }
    let mut text = Text::default();
    text.rows(detail.rows());
    output::show(&text);
}
/// An address credentials may be sent to: HTTPS, or this machine.
fn safe(address: &str) -> Result<Url> {
    let url = Url::parse(address)
        .map_err(|error| Failure::new("argument.issuer", format!("{address}: {error}")))?;
    let local = matches!(url.host_str(), Some("127.0.0.1" | "[::1]"));
    if url.scheme() == "https" || (url.scheme() == "http" && local) {
        Ok(url)
    } else {
        Err(Failure::new(
            "argument.issuer",
            format!("{address}: HTTPS is required"),
        ))
    }
}
/// The claims of an ID token, which came straight from its issuer.
fn read(token: &str) -> Result<Value> {
    let claims = token
        .split('.')
        .nth(1)
        .and_then(|part| URL_SAFE_NO_PAD.decode(part).ok())
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
    claims.ok_or_else(|| fault("The identity provider issued an unreadable ID token"))
}
/// Whether the claims are for this sign-in.
fn check(claims: &Value, identity: &Identity, nonce: &str, now: u64) -> Result<()> {
    let audience = match &claims["aud"] {
        Value::Array(audiences) => audiences.iter().any(|one| one == &identity.clientId),
        one => one == &identity.clientId,
    };
    let issuer = claims["iss"]
        .as_str()
        .map(|text| text.trim_end_matches('/'));
    if issuer != Some(identity.issuer.trim_end_matches('/'))
        || !audience
        || claims["nonce"] != nonce
        || !claims["exp"].as_u64().is_some_and(|end| end > now)
    {
        return Err(fault("The ID token is not for this sign-in"));
    }
    Ok(())
}
async fn fetched(request: reqwest::RequestBuilder) -> Result<Value> {
    let response = request
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|error| fault(error.without_url()))?;
    if !response.status().is_success() {
        return Err(fault(format!(
            "The identity provider answered {}",
            response.status()
        )));
    }
    response
        .json()
        .await
        .map_err(|error| fault(error.without_url()))
}
fn random() -> String {
    let parts = [uuid::Uuid::new_v4(), uuid::Uuid::new_v4()];
    URL_SAFE_NO_PAD.encode(parts.map(uuid::Uuid::into_bytes).concat())
}
async fn login(identity: &Identity, locale: &Locale) -> Result<Value> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(fault)?;
    let base = identity.issuer.trim_end_matches('/');
    let metadata = fetched(client.get(format!("{base}/.well-known/openid-configuration"))).await?;
    if metadata["issuer"]
        .as_str()
        .map(|issuer| issuer.trim_end_matches('/'))
        != Some(base)
    {
        return Err(fault("Sign-in metadata names another issuer"));
    }
    let endpoint = |name: &str| {
        let address = metadata[name]
            .as_str()
            .ok_or_else(|| fault(format!("Sign-in metadata names no {name}")))?;
        safe(address)
    };
    let (mut authorize, token) = (
        endpoint("authorization_endpoint")?,
        endpoint("token_endpoint")?,
    );
    let port = match identity.port {
        Some(port) => port,
        None => 0,
    };
    let listener = TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(fault)?;
    let address = listener.local_addr().map_err(fault)?;
    let redirect = format!("http://127.0.0.1:{}/callback", address.port());
    let (state, nonce, verifier) = (random(), random(), random());
    authorize.query_pairs_mut().extend_pairs([
        ("response_type", "code"),
        ("client_id", &identity.clientId),
        ("redirect_uri", &redirect),
        ("scope", "openid"),
        ("state", &state),
        ("nonce", &nonce),
        (
            "code_challenge",
            &URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier)),
        ),
        ("code_challenge_method", "S256"),
    ]);
    output::notice(locale.t(M::IdentityOpen));
    output::notice(&authorize);
    browse(&authorize);
    let code = tokio::time::timeout(WAIT, callback(&listener, &state))
        .await
        .map_err(|_| fault("Nobody signed in within five minutes"))??;

    let mut form = Url::parse("http://form").expect("A fixed URL");
    form.query_pairs_mut().extend_pairs([
        ("grant_type", "authorization_code"),
        ("code", &code),
        ("redirect_uri", &redirect),
        ("client_id", &identity.clientId),
        ("code_verifier", &verifier),
    ]);
    if let Some(file) = &identity.passwordFile {
        let password = crate::gateway::readSecret(Some(file), false, locale)?;
        form.query_pairs_mut()
            .append_pair("client_secret", &password);
    }
    let body = form.query().expect("A form has fields").to_owned();
    let granted = fetched(
        client
            .post(token)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body),
    )
    .await?;
    let token = granted["id_token"]
        .as_str()
        .ok_or_else(|| fault("The identity provider issued no ID token"))?;
    let claims = read(token)?;
    let now = crate::statistics::now() / 1000;
    check(&claims, identity, &nonce, now)?;
    keep(&identity.file, token)?;
    Ok(claims)
}
fn keep(file: &Path, token: &str) -> Result<()> {
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(fault)?;
    }
    crate::durable::replace(file, token.as_bytes()).map_err(fault)
}
/// Opens the address in the operator's browser; the address is shown for when none opens.
fn browse(address: &Url) {
    let (program, arguments): (&str, &[&str]) = if cfg!(windows) {
        ("rundll32", &["url.dll,FileProtocolHandler"])
    } else if cfg!(target_os = "macos") {
        ("open", &[])
    } else {
        ("xdg-open", &[])
    };
    let started = std::process::Command::new(program)
        .args(arguments)
        .arg(address.as_str())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    if let Err(error) = started {
        output::notice(format!("{program}: {error}"));
    }
}
/// The code the browser brings back.
async fn callback(listener: &TcpListener, state: &str) -> Result<String> {
    loop {
        let (mut stream, _) = listener.accept().await.map_err(fault)?;
        let Ok(Some(target)) =
            tokio::time::timeout(Duration::from_secs(5), requested(&mut stream)).await
        else {
            continue;
        };
        let answer = returned(&target, state);
        let (status, text) = match &answer {
            None => ("404 Not Found", "Not found"),
            Some(Ok(_)) => ("200 OK", "Signed in. This page can be closed."),
            Some(Err(_)) => ("400 Bad Request", "Sign-in failed."),
        };
        let reply = format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
            text.len()
        );
        // The browser may have gone; the code it brought counts all the same.
        stream.write_all(reply.as_bytes()).await.ok();
        if let Some(answer) = answer {
            return answer;
        }
    }
}
/// The target of a GET request.
async fn requested(stream: &mut TcpStream) -> Option<String> {
    let mut bytes = Vec::new();
    while !bytes.windows(4).any(|end| end == b"\r\n\r\n") {
        if bytes.len() > 16384 || stream.read_buf(&mut bytes).await.ok()? == 0 {
            return None;
        }
    }
    let text = String::from_utf8(bytes).ok()?;
    let mut words = text.lines().next()?.split(' ');
    (words.next()? == "GET").then(|| words.next().map(str::to_owned))?
}
/// What a request for the callback brings; a request for another page or state brings nothing.
fn returned(target: &str, state: &str) -> Option<Result<String>> {
    let url = Url::parse(&format!("http://127.0.0.1{target}")).ok()?;
    let field = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    if url.path() != "/callback" || field("state").as_deref() != Some(state) {
        return None;
    }
    if let Some(error) = field("error") {
        return Some(Err(fault(format!(
            "The identity provider refused: {error}"
        ))));
    }
    field("code").map(Ok)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn callbackIsTakenOnlyWithItsState() {
        assert!(returned("/callback?code=a&state=s", "s").unwrap().is_ok());
        assert!(
            returned("/callback?error=denied&state=s", "s")
                .unwrap()
                .is_err()
        );
        for target in [
            "/callback?code=a&state=x",
            "/callback?code=a",
            "/favicon.ico",
        ] {
            assert!(returned(target, "s").is_none(), "{target}");
        }
    }
    #[test]
    fn idTokenMustBeForThisSignIn() {
        let identity = Identity {
            issuer: "https://id.example/".into(),
            clientId: "desk".into(),
            file: "token".into(),
            passwordFile: None,
            port: None,
        };
        let claims = json!({"iss":"https://id.example","aud":["desk"],"nonce":"n","exp":10});
        let encoded = URL_SAFE_NO_PAD.encode(claims.to_string());
        assert_eq!(read(&format!("head.{encoded}.sign")).unwrap(), claims);
        assert!(check(&claims, &identity, "n", 9).is_ok());
        assert!(check(&claims, &identity, "n", 10).is_err());
        assert!(check(&claims, &identity, "other", 9).is_err());
        assert!(safe("http://id.example").is_err());
        assert!(read("opaque").is_err());
    }
}
