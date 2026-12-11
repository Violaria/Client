//! The enterprise identity with which the Host signs in to MCP servers. Signing in asks the
//! identity provider for an ID token in the browser and keeps it in a private file, which the
//! Host reads as a secret.
use super::{
    Commands::IdentityOperation,
    State::{Settings, UpdateSettings},
};
use crate::{
    Locale,
    Messages::Message as M,
    Output,
    Present::{Detail, Text},
    Transport::{Failure, Result},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use clap::ArgMatches;
use reqwest::Url;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{path::Path, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

/// How long signing in may take in the browser.
const Wait: Duration = Duration::from_secs(300);

use ArmillaryClient::ClientSettings::McpIdentitySettings as Identity;
fn Fault(Error: impl std::fmt::Display) -> Failure {
    Failure::New("Identity.Login", Error.to_string())
}

pub(super) async fn Execute(
    Operation: IdentityOperation,
    Arguments: &ArgMatches,
    Locale: &Locale,
    Settings: &mut Settings,
    JsonMode: bool,
) -> Result<()> {
    let Named = |Name: &str| Arguments.get_one::<String>(Name).cloned();
    if Operation == IdentityOperation::Setup {
        let Issuer = super::Arguments::Value(Arguments, "Issuer")?.to_owned();
        Safe(&Issuer)?;
        let File = super::Arguments::Value(Arguments, "File")?;
        let Port = match Named("Port") {
            Some(Port) => Some(
                Port.parse()
                    .map_err(|_| Failure::New("Argument.Port", Port.clone()))?,
            ),
            None => None,
        };
        let NewIdentity = Identity {
            Issuer,
            ClientId: super::Arguments::Value(Arguments, "ClientId")?.to_owned(),
            File: std::path::absolute(File).map_err(Fault)?,
            PasswordFile: Named("PasswordFile"),
            Port,
        };
        return UpdateSettings(Settings, |Fresh| Fresh.McpIdentity = Some(NewIdentity));
    }
    let Identity = Settings
        .McpIdentity
        .clone()
        .ok_or_else(|| Failure::New("Identity.Unset", "Run mcp setup first"))?;
    match Operation {
        IdentityOperation::Setup => Ok(()),
        IdentityOperation::Login => {
            let Claims = Login(&Identity, Locale).await?;
            Show(&Identity, Some(&Claims), Locale, JsonMode);
            Ok(())
        }
        IdentityOperation::Show => {
            let Claims = match std::fs::read_to_string(&Identity.File) {
                Ok(Token) => Some(Read(Token.trim())?),
                Err(Error) if Error.kind() == std::io::ErrorKind::NotFound => None,
                Err(Error) => return Err(Fault(Error)),
            };
            Show(&Identity, Claims.as_ref(), Locale, JsonMode);
            Ok(())
        }
        IdentityOperation::Clear => {
            match std::fs::remove_file(&Identity.File) {
                Err(Error) if Error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(Fault(Error));
                }
                _ => {}
            }
            UpdateSettings(Settings, |Fresh| Fresh.McpIdentity = None)
        }
    }
}
fn Show(Identity: &Identity, Claims: Option<&Value>, Locale: &Locale, JsonMode: bool) {
    let Expires = Claims.and_then(|Claims| Claims["exp"].as_u64());
    if JsonMode {
        Output::Line(
            json!({"Issuer":Identity.Issuer,"ClientId":Identity.ClientId,
            "File":Identity.File,"ExpiresAtUnixMs":Expires.map(|Seconds| Seconds * 1000)}),
        );
        return;
    }
    let mut Detail = Detail::default();
    Detail
        .Text(Locale.T(M::IdentityIssuer), &Identity.Issuer)
        .Text(Locale.T(M::IdentityClientId), &Identity.ClientId)
        .Text(
            Locale.T(M::IdentityFile),
            Identity.File.display().to_string(),
        );
    let Time = Expires
        .and_then(|Seconds| i64::try_from(Seconds).ok())
        .and_then(|Seconds| time::OffsetDateTime::from_unix_timestamp(Seconds).ok());
    if let Some(Time) = Time {
        Detail.Text(Locale.T(M::IdentityExpires), Time.to_string());
    }
    let mut Text = Text::default();
    Text.Rows(Detail.Rows());
    Output::Show(&Text);
}
/// An address credentials may be sent to: HTTPS, or this machine.
fn Safe(Address: &str) -> Result<Url> {
    let Url = Url::parse(Address)
        .map_err(|Error| Failure::New("Argument.Issuer", format!("{Address}: {Error}")))?;
    let Local = matches!(Url.host_str(), Some("127.0.0.1" | "[::1]"));
    if Url.scheme() == "https" || (Url.scheme() == "http" && Local) {
        Ok(Url)
    } else {
        Err(Failure::New(
            "Argument.Issuer",
            format!("{Address}: HTTPS is required"),
        ))
    }
}
/// The claims of an ID token, which came straight from its issuer.
fn Read(Token: &str) -> Result<Value> {
    let Claims = Token
        .split('.')
        .nth(1)
        .and_then(|Part| URL_SAFE_NO_PAD.decode(Part).ok())
        .and_then(|Bytes| serde_json::from_slice::<Value>(&Bytes).ok());
    Claims.ok_or_else(|| Fault("The identity provider issued an unreadable ID token"))
}
/// Whether the claims are for this sign-in.
fn Check(Claims: &Value, Identity: &Identity, Nonce: &str, Now: u64) -> Result<()> {
    let Audience = match &Claims["aud"] {
        Value::Array(Audiences) => Audiences.iter().any(|One| One == &Identity.ClientId),
        One => One == &Identity.ClientId,
    };
    let Issuer = Claims["iss"]
        .as_str()
        .map(|Text| Text.trim_end_matches('/'));
    if Issuer != Some(Identity.Issuer.trim_end_matches('/'))
        || !Audience
        || Claims["nonce"] != Nonce
        || !Claims["exp"].as_u64().is_some_and(|End| End > Now)
    {
        return Err(Fault("The ID token is not for this sign-in"));
    }
    Ok(())
}
async fn Fetched(Request: reqwest::RequestBuilder) -> Result<Value> {
    let Response = Request
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|Error| Fault(Error.without_url()))?;
    if !Response.status().is_success() {
        return Err(Fault(format!(
            "The identity provider answered {}",
            Response.status()
        )));
    }
    Response
        .json()
        .await
        .map_err(|Error| Fault(Error.without_url()))
}
fn Random() -> String {
    let Parts = [uuid::Uuid::new_v4(), uuid::Uuid::new_v4()];
    URL_SAFE_NO_PAD.encode(Parts.map(uuid::Uuid::into_bytes).concat())
}
async fn Login(Identity: &Identity, Locale: &Locale) -> Result<Value> {
    let Client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(Fault)?;
    let Base = Identity.Issuer.trim_end_matches('/');
    let Metadata = Fetched(Client.get(format!("{Base}/.well-known/openid-configuration"))).await?;
    if Metadata["issuer"]
        .as_str()
        .map(|Issuer| Issuer.trim_end_matches('/'))
        != Some(Base)
    {
        return Err(Fault("Sign-in metadata names another issuer"));
    }
    let Endpoint = |Name: &str| {
        let Address = Metadata[Name]
            .as_str()
            .ok_or_else(|| Fault(format!("Sign-in metadata names no {Name}")))?;
        Safe(Address)
    };
    let (mut Authorize, Token) = (
        Endpoint("authorization_endpoint")?,
        Endpoint("token_endpoint")?,
    );
    let Port = match Identity.Port {
        Some(Port) => Port,
        None => 0,
    };
    let Listener = TcpListener::bind(("127.0.0.1", Port))
        .await
        .map_err(Fault)?;
    let Address = Listener.local_addr().map_err(Fault)?;
    let Redirect = format!("http://127.0.0.1:{}/callback", Address.port());
    let (State, Nonce, Verifier) = (Random(), Random(), Random());
    Authorize.query_pairs_mut().extend_pairs([
        ("response_type", "code"),
        ("client_id", &Identity.ClientId),
        ("redirect_uri", &Redirect),
        ("scope", "openid"),
        ("state", &State),
        ("nonce", &Nonce),
        (
            "code_challenge",
            &URL_SAFE_NO_PAD.encode(Sha256::digest(&Verifier)),
        ),
        ("code_challenge_method", "S256"),
    ]);
    Output::Notice(Locale.T(M::IdentityOpen));
    Output::Notice(&Authorize);
    Browse(&Authorize);
    let Code = tokio::time::timeout(Wait, Callback(&Listener, &State))
        .await
        .map_err(|_| Fault("Nobody signed in within five minutes"))??;

    let mut Form = Url::parse("http://form").expect("A fixed URL");
    Form.query_pairs_mut().extend_pairs([
        ("grant_type", "authorization_code"),
        ("code", &Code),
        ("redirect_uri", &Redirect),
        ("client_id", &Identity.ClientId),
        ("code_verifier", &Verifier),
    ]);
    if let Some(File) = &Identity.PasswordFile {
        let Password = crate::Gateway::ReadSecret(Some(File), false, Locale)?;
        Form.query_pairs_mut()
            .append_pair("client_secret", &Password);
    }
    let Body = Form.query().expect("A form has fields").to_owned();
    let Granted = Fetched(
        Client
            .post(Token)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(Body),
    )
    .await?;
    let Token = Granted["id_token"]
        .as_str()
        .ok_or_else(|| Fault("The identity provider issued no ID token"))?;
    let Claims = Read(Token)?;
    let Now = crate::UsageStatistics::Now() / 1000;
    Check(&Claims, Identity, &Nonce, Now)?;
    Keep(&Identity.File, Token)?;
    Ok(Claims)
}
fn Keep(File: &Path, Token: &str) -> Result<()> {
    if let Some(Parent) = File.parent() {
        std::fs::create_dir_all(Parent).map_err(Fault)?;
    }
    crate::Durable::ReplaceFile(File, Token.as_bytes()).map_err(Fault)
}
/// Opens the address in the operator's browser; the address is shown for when none opens.
fn Browse(Address: &Url) {
    let (Program, Arguments): (&str, &[&str]) = if cfg!(windows) {
        ("rundll32", &["url.dll,FileProtocolHandler"])
    } else if cfg!(target_os = "macos") {
        ("open", &[])
    } else {
        ("xdg-open", &[])
    };
    let Started = std::process::Command::new(Program)
        .args(Arguments)
        .arg(Address.as_str())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    if let Err(Error) = Started {
        Output::Notice(format!("{Program}: {Error}"));
    }
}
/// The code the browser brings back.
async fn Callback(Listener: &TcpListener, State: &str) -> Result<String> {
    loop {
        let (mut Stream, _) = Listener.accept().await.map_err(Fault)?;
        let Ok(Some(Target)) =
            tokio::time::timeout(Duration::from_secs(5), Requested(&mut Stream)).await
        else {
            continue;
        };
        let Answer = Returned(&Target, State);
        let (Status, Text) = match &Answer {
            None => ("404 Not Found", "Not found"),
            Some(Ok(_)) => ("200 OK", "Signed in. This page can be closed."),
            Some(Err(_)) => ("400 Bad Request", "Sign-in failed."),
        };
        let Reply = format!(
            "HTTP/1.1 {Status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{Text}",
            Text.len()
        );
        // The browser may have gone; the code it brought counts all the same.
        Stream.write_all(Reply.as_bytes()).await.ok();
        if let Some(Answer) = Answer {
            return Answer;
        }
    }
}
/// The target of a GET request.
async fn Requested(Stream: &mut TcpStream) -> Option<String> {
    let mut Bytes = Vec::new();
    while !Bytes.windows(4).any(|End| End == b"\r\n\r\n") {
        if Bytes.len() > 16384 || Stream.read_buf(&mut Bytes).await.ok()? == 0 {
            return None;
        }
    }
    let Text = String::from_utf8(Bytes).ok()?;
    let mut Words = Text.lines().next()?.split(' ');
    (Words.next()? == "GET").then(|| Words.next().map(str::to_owned))?
}
/// What a request for the callback brings; a request for another page or state brings nothing.
fn Returned(Target: &str, State: &str) -> Option<Result<String>> {
    let Url = Url::parse(&format!("http://127.0.0.1{Target}")).ok()?;
    let Field = |Name: &str| {
        Url.query_pairs()
            .find(|(Key, _)| Key == Name)
            .map(|(_, Value)| Value.into_owned())
    };
    if Url.path() != "/callback" || Field("state").as_deref() != Some(State) {
        return None;
    }
    if let Some(Error) = Field("error") {
        return Some(Err(Fault(format!(
            "The identity provider refused: {Error}"
        ))));
    }
    Field("code").map(Ok)
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn CallbackIsTakenOnlyWithItsState() {
        assert!(Returned("/callback?code=a&state=s", "s").unwrap().is_ok());
        assert!(
            Returned("/callback?error=denied&state=s", "s")
                .unwrap()
                .is_err()
        );
        for Target in [
            "/callback?code=a&state=x",
            "/callback?code=a",
            "/favicon.ico",
        ] {
            assert!(Returned(Target, "s").is_none(), "{Target}");
        }
    }
    #[test]
    fn IdTokenMustBeForThisSignIn() {
        let Identity = Identity {
            Issuer: "https://id.example/".into(),
            ClientId: "Desk".into(),
            File: "Token".into(),
            PasswordFile: None,
            Port: None,
        };
        let Claims = json!({"iss":"https://id.example","aud":["desk"],"nonce":"n","exp":10});
        let Encoded = URL_SAFE_NO_PAD.encode(Claims.to_string());
        assert_eq!(Read(&format!("head.{Encoded}.sign")).unwrap(), Claims);
        assert!(Check(&Claims, &Identity, "n", 9).is_ok());
        assert!(Check(&Claims, &Identity, "n", 10).is_err());
        assert!(Check(&Claims, &Identity, "Other", 9).is_err());
        assert!(Safe("http://id.example").is_err());
        assert!(Read("Opaque").is_err());
    }
}
