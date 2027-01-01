//! Optional private stream to a verified visual bridge. Its owner is one lease.
//! No request or reply is cached. Taking the pipe out before the first await
//! makes dropping a cancelled exchange close it, including any unread response.
use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Clone, Default)]
pub(super) struct Session(Arc<tokio::sync::Mutex<Option<Pipe>>>);
struct Pipe {
    Transport: String,
    Package: String,
    Child: tokio::process::Child,
}

pub(super) fn Blocked(Reason: &str) -> DeviceFault {
    // Only the Host maps the bounded stage to a public reason.
    if Reason.len() <= 24
        && Reason
            .strip_prefix("Blocked.")
            .is_some_and(|S| !S.is_empty() && S.bytes().all(|B| B.is_ascii_alphabetic()))
    {
        Fault("Phone.Protected", Reason)
    } else {
        Protected()
    }
}

impl Session {
    pub(super) async fn Invoke(
        &self,
        Transport: &str,
        Component: &str,
        Command: &Value,
    ) -> Outcome<Value> {
        let mut Held = self.0.lock().await;
        let Current = Held.take();
        let Some(Program) = std::env::var_os("ARMILLARY_ANDROID_CHANNEL").filter(|_| {
            Command.get("Visual").is_some()
                && Component.strip_suffix("/.Bridge") == Some(Adapter::ControlsPackage)
        }) else {
            drop(Current);
            return InvokeBridge(Transport, Component, Command).await;
        };
        let Package = Command["Package"].as_str().ok_or_else(Deny)?;
        let mut Link = match Current.filter(|P| P.Transport == Transport && P.Package == Package) {
            Some(P) => P,
            _ if Command["Action"] == "Observe" && Path::new(&Program).is_absolute() => Pipe {
                Transport: Transport.into(),
                Package: Package.into(),
                Child: tokio::process::Command::new(Program)
                    .arg(Transport)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .kill_on_drop(true)
                    .spawn()
                    .map_err(|_| Fault("Phone.Offline", "Control channel unavailable"))?,
            },
            _ => return Err(Stale()),
        };
        let Child = &mut Link.Child;
        let Answer = tokio::time::timeout(
            BridgeTimeout(Command),
            Exchange(
                Child.stdin.as_mut().ok_or_else(Unknown)?,
                Child.stdout.as_mut().ok_or_else(Unknown)?,
                Command,
            ),
        )
        .await
        .map_err(|_| Unknown())?
        .map_err(|_| Unknown())?;
        // A calibration activity temporarily owns the display. End its accessibility
        // session before the mandatory new observation of the application.
        if Command["Action"] != "Calibrate" {
            *Held = Some(Link);
        }
        Ok(Answer)
    }
}
async fn Exchange(
    Writer: &mut (impl tokio::io::AsyncWrite + Unpin),
    Reader: &mut (impl tokio::io::AsyncRead + Unpin),
    Command: &Value,
) -> std::io::Result<Value> {
    let Data = serde_json::to_vec(Command)?;
    if Data.len() > 20480 {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    Writer.write_u32(Data.len() as u32).await?;
    Writer.write_all(&Data).await?;
    Writer.flush().await?;
    let N = Reader.read_u32().await?;
    if u64::from(N) > LimitPhoneProbeBytes {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let mut Result = vec![0; N as usize];
    Reader.read_exact(&mut Result).await?;
    Ok(serde_json::from_slice(&Result)?)
}

#[cfg(test)]
#[tokio::test]
async fn ChannelFramesAreBoundedAndNeverResent() {
    let Query = json!({"Action":"Observe"});
    let mut Sent = Vec::new();
    let mut Replies = &b"\0\0\0\x02{}\0\0\0\x02[]"[..];
    for Expected in [json!({}), json!([])] {
        assert_eq!(
            Exchange(&mut Sent, &mut Replies, &Query).await.unwrap(),
            Expected
        );
    }
    for mut Input in [
        &b""[..],
        b"\xff\xff\xff\xff",
        b"\0\0\0\x04{}",
        b"\0\0\0\x01{",
    ] {
        assert!(Exchange(&mut Sent, &mut Input, &Query).await.is_err());
    }
    assert!(
        Exchange(&mut Sent, &mut Replies, &json!("x".repeat(20480)))
            .await
            .is_err()
    );
    let mut Frame = (Query.to_string().len() as u32).to_be_bytes().to_vec();
    Frame.extend(Query.to_string().as_bytes());
    assert_eq!(Sent, Frame.repeat(6));
}
