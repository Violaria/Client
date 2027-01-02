//! Operating system services shared by client interfaces and local tools.

pub mod Durable;
use std::{fs, io, path::Path};
pub mod Background;
pub(crate) mod Desktop;
pub mod Processes;
pub(crate) mod Shell;
pub mod Update;
use std::io::ErrorKind;
use std::process::Stdio;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
pub(crate) mod Clipboard;
pub mod DeviceCapabilities;
pub mod DeviceShells;
pub mod Helpers;
pub mod InputModules;
pub mod Machine;
pub(crate) mod Paths;
#[cfg(target_os = "linux")]
pub(crate) mod Portal;
pub mod Profile;
#[cfg(target_os = "linux")]
pub(crate) mod Serial;
pub(crate) mod Sound;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub(crate) mod SystemInput;
#[cfg(target_os = "linux")]
pub(crate) mod UsbLinks;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub(crate) mod Video;

/// New state files are private from the first write. Windows inherits the profile ACL.
pub fn PrivateFile() -> fs::OpenOptions {
    let mut Options = fs::OpenOptions::new();
    Options.write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut Options, 0o600);
    Options
}

/// Create private parents without changing the permissions of existing ancestors.
pub fn CreateDirectories(Directory: &Path) -> io::Result<()> {
    let mut Options = fs::DirBuilder::new();
    Options.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut Options, 0o700);
    Options.create(Directory)
}

pub fn PrivateDirectory(Directory: &Path) -> io::Result<()> {
    CreateDirectories(Directory)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(Directory, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg(unix)]
pub fn SharedPermissions(Metadata: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    Metadata.permissions().mode() & 0o077 != 0
}

#[cfg(not(unix))]
pub fn SharedPermissions(_Metadata: &fs::Metadata) -> bool {
    // The owner/group/other bits have no equivalent on a Windows profile.
    false
}

/// Wait for Ctrl+C or an operating system termination request.
pub async fn Interrupted() {
    #[cfg(unix)]
    {
        if let Ok(mut Signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            tokio::select! {_=tokio::signal::ctrl_c()=>{},_=Signal.recv()=>{}}
            return;
        }
    }
    // A listener that cannot be installed completes this too, and the command
    // then stops as it does when interrupted.
    let _ = tokio::signal::ctrl_c().await;
}

pub fn Browse(Address: &url::Url) -> Result<(), (&'static str, io::Error)> {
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
    Started.map(|_| ()).map_err(|Error| (Program, Error))
}
pub async fn InstallExtension(Program: &str, File: &Path) -> io::Result<std::process::Output> {
    let mut Command = if cfg!(windows) {
        let mut Command = tokio::process::Command::new("cmd");
        Command.args(["/C", Program]);
        Command
    } else {
        tokio::process::Command::new(Program)
    };
    Command.arg("--install-extension").arg(File).output().await
}
const OutputBytes: u64 = 4096;
/// The first line a shell command prints when it reads `input`.
pub async fn StatusLine(Command: &str, Input: &str) -> io::Result<String> {
    let (Shell, Flag) = if cfg!(windows) {
        ("cmd", "/C")
    } else {
        ("sh", "-c")
    };
    let mut Child = Command::new(Shell)
        .args([Flag, Command])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    if let Some(mut Stdin) = Child.stdin.take() {
        // A command need not read its input.
        match Stdin.write_all(Input.as_bytes()).await {
            Err(Error) if Error.kind() != ErrorKind::BrokenPipe => return Err(Error),
            _ => {}
        }
    }
    let mut Bytes = Vec::new();
    if let Some(Stdout) = Child.stdout.take() {
        Stdout.take(OutputBytes).read_to_end(&mut Bytes).await?;
    }
    let Text = String::from_utf8_lossy(&Bytes);
    Ok(match Text.lines().next() {
        Some(Line) => Line.to_owned(),
        None => String::new(),
    })
}

/// Remove only the Windows extended path marker from display text.
pub(crate) fn DisplayPath(Path: &str) -> &str {
    Path.strip_prefix(r"\\?\").unwrap_or(Path)
}
