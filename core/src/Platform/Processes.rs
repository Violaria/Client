//! Client processes used by the terminal and remote sessions.
use crate::Transport::{Failure, Result};
use std::{path::Path, process::Stdio};
use tokio::process::Command;

fn Fault(Error: impl std::fmt::Display) -> Failure {
    Failure::New("Project.Ssh", Error.to_string())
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
pub async fn RemoteInput(Host: &str, Script: &str, Input: &Path) -> Result<String> {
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

pub fn RemoteTerminal(
    Host: &str,
    Here: u16,
    There: u16,
    Script: &str,
) -> Result<tokio::process::Child> {
    Command::new("ssh")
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
        .arg(Script)
        .kill_on_drop(true)
        .spawn()
        .map_err(Fault)
}
pub fn Report(Program: &Path, Arguments: Vec<String>) -> std::io::Result<std::process::Child> {
    std::process::Command::new(Program)
        .args(Arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}
