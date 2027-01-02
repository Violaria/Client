//! Text for the clipboard of this computer, written by the program its system
//! brings for that. The text goes in over standard input, never as an argument.
use std::{process::Stdio, time::Duration};
use tokio::{io::AsyncWriteExt, process::Command};

/// The keys that paste here.
#[cfg(target_os = "macos")]
pub const Paste: &str = "Win+V";
#[cfg(not(target_os = "macos"))]
pub const Paste: &str = "Ctrl+V";

const Limit: Duration = Duration::from_secs(5);

#[cfg(windows)]
const NoWindow: u32 = 0x0800_0000;

/// The program and its input. Windows reads the text in ASCII, whatever the
/// code page of its console is.
#[cfg(windows)]
fn Writer(Text: &str) -> (Command, Vec<u8>) {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut Program = Command::new("powershell.exe");
    Program.creation_flags(NoWindow).args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "$Bytes = [Convert]::FromBase64String([Console]::In.ReadToEnd()); Set-Clipboard -Value ([Text.Encoding]::UTF8.GetString($Bytes)) -ErrorAction Stop",
    ]);
    (Program, STANDARD.encode(Text).into_bytes())
}
#[cfg(target_os = "macos")]
fn Writer(Text: &str) -> (Command, Vec<u8>) {
    let mut Program = Command::new("pbcopy");
    Program.env("LC_CTYPE", "UTF-8");
    (Program, Text.into())
}
#[cfg(not(any(windows, target_os = "macos")))]
fn Writer(Text: &str) -> (Command, Vec<u8>) {
    let Program = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        Command::new("wl-copy")
    } else {
        let mut Program = Command::new("xclip");
        Program.args(["-selection", "clipboard"]);
        Program
    };
    (Program, Text.into())
}

/// Whether an input method takes the keys typed now and writes other text.
/// Where that cannot be told, the keys count as what they are.
pub async fn Composes() -> bool {
    for (Program, Composing) in Askers() {
        if let Some(Answer) = Asked(Program).await {
            return Composing(Answer.trim());
        }
    }
    false
}
type Asker = (Command, fn(&str) -> bool);
/// Programs that know the input method, and what their answers mean.
#[cfg(windows)]
fn Askers() -> Vec<Asker> {
    // The input method of the window in front: whether it is on, and its mode,
    // whose lowest bit stands for its own script rather than Latin letters.
    const Script: &str = "$User = Add-Type -PassThru -Name Ime -Namespace Armillary -MemberDefinition '[DllImport(\"user32.dll\")] public static extern IntPtr GetForegroundWindow(); [DllImport(\"imm32.dll\")] public static extern IntPtr ImmGetDefaultIMEWnd(IntPtr Window); [DllImport(\"user32.dll\")] public static extern IntPtr SendMessageTimeout(IntPtr Window, uint Message, IntPtr Word, IntPtr Long, uint Flags, uint Limit, out IntPtr Result);'; $Window = $User::ImmGetDefaultIMEWnd($User::GetForegroundWindow()); foreach ($Question in 5, 1) { $Answer = [IntPtr]::Zero; [void]$User::SendMessageTimeout($Window, 0x283, [IntPtr]$Question, [IntPtr]::Zero, 2, 500, [ref]$Answer); [Console]::Write(\"$Answer \") }";
    let mut Program = Command::new("powershell.exe");
    Program
        .creation_flags(NoWindow)
        .args(["-NoProfile", "-NonInteractive", "-Command", Script]);
    vec![(Program, Native)]
}
#[cfg(any(test, windows))]
fn Native(Answer: &str) -> bool {
    let mut Numbers = Answer.split(' ').map(str::parse::<u32>);
    matches!((Numbers.next(), Numbers.next()), (Some(Ok(On)), Some(Ok(Mode))) if On != 0 && Mode & 1 != 0)
}
#[cfg(target_os = "macos")]
fn Askers() -> Vec<Asker> {
    vec![]
}
#[cfg(not(any(windows, target_os = "macos")))]
fn Askers() -> Vec<Asker> {
    let mut Ibus = Command::new("ibus");
    Ibus.arg("engine");
    vec![
        (Command::new("fcitx5-remote"), |Answer| Answer == "2"),
        (Ibus, |Answer| {
            !Answer.is_empty() && !Answer.starts_with("xkb:")
        }),
    ]
}
async fn Asked(mut Program: Command) -> Option<String> {
    let Running = Program
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    let Output = tokio::time::timeout(Limit, Running).await.ok()?.ok()?;
    Output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&Output.stdout).into_owned())
}
pub async fn Copy(Text: &str) -> std::io::Result<()> {
    // GNOME keeps the clipboard from programs without a window.
    #[cfg(target_os = "linux")]
    {
        let Given = Text.to_owned();
        let Taken = tokio::task::spawn_blocking(move || super::Portal::Copy(&Given)).await;
        if Taken.is_ok_and(|Taken| Taken) {
            return Ok(());
        }
    }
    let (Program, Input) = Writer(Text);
    Feed(Program, &Input).await
}
async fn Feed(mut Program: Command, Input: &[u8]) -> std::io::Result<()> {
    let mut Running = Program
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let Work = async {
        if let Some(mut Pipe) = Running.stdin.take() {
            Pipe.write_all(Input).await?;
            Pipe.shutdown().await?;
        }
        Running.wait().await
    };
    let Ended = tokio::time::timeout(Limit, Work)
        .await
        .map_err(|_| std::io::ErrorKind::TimedOut)??;
    Ended
        .success()
        .then_some(())
        .ok_or_else(|| std::io::Error::other("The clipboard program failed"))
}

#[cfg(all(test, unix))]
mod Tests {
    use super::*;

    #[test]
    fn OnlyAnInputMethodInItsOwnScriptComposes() {
        assert!(Native("1 1025"));
        assert!(!Native("1 1024") && !Native("0 1") && !Native("0 0") && !Native(""));
    }
    #[tokio::test]
    async fn TheProgramReadsTheTextAndItsFailureIsToldApart() {
        let Folder = tempfile::tempdir().unwrap();
        let Target = Folder.path().join("text");
        let mut Program = Command::new("tee");
        Program.arg(&Target);
        Feed(Program, "你好 world".as_bytes()).await.unwrap();
        assert_eq!(std::fs::read_to_string(&Target).unwrap(), "你好 world");
        assert!(Feed(Command::new("false"), b"").await.is_err());
        assert!(Feed(Command::new("no-such-program"), b"").await.is_err());
    }
}
