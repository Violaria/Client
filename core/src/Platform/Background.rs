//! Start the client connection separately from the terminal.
use crate::Transport::{Failure, Result};
use std::path::Path;

pub fn Start(Program: &Path, Server: &str, KeyFile: Option<&Path>) -> Result<()> {
    let Failed = |Error: std::io::Error| Failure::New("Device.Background", Error.to_string());
    let mut Command = std::process::Command::new(Program);
    Command.args(["--Server", Server]);
    if let Some(KeyFile) = KeyFile {
        Command
            .arg("--KeyFile")
            .arg(std::path::absolute(KeyFile).map_err(Failed)?);
    }
    Command
        .args(["Device", "Connect", "--Background"])
        // The folder the interface was started in stays free to be moved or deleted.
        .current_dir(crate::Profile::StateHome()?)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    Detached(Command).map_err(Failed)
}
/// Starts a process that the end of this one and of its terminal leaves running.
#[cfg(windows)]
fn Detached(mut Command: std::process::Command) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    const NewProcessGroup: u32 = 0x0000_0200;
    const BreakawayFromJob: u32 = 0x0100_0000;
    const CreateNoWindow: u32 = 0x0800_0000;
    let Apart = NewProcessGroup | CreateNoWindow;
    // A terminal may keep its processes in a job that does not let them leave.
    if Command
        .creation_flags(Apart | BreakawayFromJob)
        .spawn()
        .is_err()
    {
        Command.creation_flags(Apart).spawn()?;
    }
    Ok(())
}
#[cfg(not(windows))]
fn Detached(mut Command: std::process::Command) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    Command.process_group(0).spawn()?;
    Ok(())
}
fn Ran(Command: &mut std::process::Command) -> Result<()> {
    let Failed = |Message: String| Failure::New("Device.Startup", Message);
    let Output = Command
        .output()
        .map_err(|Error| Failed(Error.to_string()))?;
    if Output.status.success() {
        Ok(())
    } else {
        Err(Failed(
            String::from_utf8_lossy(&Output.stderr).trim().to_owned(),
        ))
    }
}
/// Starts the connection when the operator signs in to this device.
#[cfg(windows)]
pub fn Startup(On: bool) -> Result<()> {
    const Key: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    let mut Command = std::process::Command::new("reg");
    if On {
        let Program = std::env::current_exe()
            .map_err(|Error| Failure::New("Device.Startup", Error.to_string()))?;
        // The console host runs it without a window.
        let Line = format!(
            "conhost.exe --headless \"{}\" device connect",
            Program.display()
        );
        Command.args([
            "add",
            Key,
            "/v",
            "Armillary",
            "/t",
            "REG_SZ",
            "/d",
            &Line,
            "/f",
        ]);
    } else {
        Command.args(["delete", Key, "/v", "Armillary", "/f"]);
    }
    Ran(&mut Command)
}
#[cfg(not(windows))]
pub fn Startup(On: bool) -> Result<()> {
    let Failed = |Error: std::io::Error| Failure::New("Device.Startup", Error.to_string());
    const UnitName: &str = "armillary-device.service";
    let Directory = crate::Profile::ConfigHome()?
        .parent()
        .ok_or_else(|| Failure::New("File.Home", "No configuration directory"))?
        .join("systemd/user");
    let Systemctl = || {
        let mut Command = std::process::Command::new("systemctl");
        Command.arg("--user");
        Command
    };
    if On {
        let Program = std::env::current_exe().map_err(Failed)?;
        std::fs::create_dir_all(&Directory).map_err(Failed)?;
        let Unit = format!(
            "[Unit]\nDescription=Armillary device connection\nAfter=network-online.target\n\n[Service]\nExecStart=\"{}\" device connect\nRestart=always\nRestartSec=5\n\n[Install]\nWantedBy=default.target\n",
            Program.display()
        );
        std::fs::write(Directory.join(UnitName), Unit).map_err(Failed)?;
        Ran(Systemctl().arg("daemon-reload"))?;
        Ran(Systemctl().args(["enable", "--now", UnitName]))
    } else {
        Ran(Systemctl().args(["disable", "--now", UnitName]))?;
        std::fs::remove_file(Directory.join(UnitName)).map_err(Failed)
    }
}
