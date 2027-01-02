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
pub fn StartAt(Program: &Path, Endpoint: &str) -> Result<()> {
    ArmillaryProtocol::DeviceEndpointAddress::Parse(Endpoint)
        .map_err(|_| Failure::New("Device.PairingInput", "Invalid device address"))?;
    let mut Command = std::process::Command::new(Program);
    Command
        .args(["device", "connect", "--endpoint", Endpoint, "--background"])
        .env_remove("ARMILLARY_KEY_FILE")
        .current_dir(crate::Profile::StateHome()?)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    Detached(Command).map_err(|Error| Failure::New("Device.Background", Error.to_string()))
}

pub fn Startup(On: bool) -> Result<()> {
    StartupAt(On, None)
}
fn EndpointArguments(Endpoint: Option<&str>) -> Result<String> {
    let Some(Address) = Endpoint else {
        return Ok(String::new());
    };
    ArmillaryProtocol::DeviceEndpointAddress::Parse(Address)
        .map_err(|_| Failure::New("Device.PairingInput", "Invalid device address"))?;
    Ok(format!(" --endpoint {Address}"))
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
pub fn StartupAt(On: bool, Endpoint: Option<&str>) -> Result<()> {
    let Extra = EndpointArguments(Endpoint)?;
    const Key: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    let mut Command = std::process::Command::new("reg");
    if On {
        let Program = std::env::current_exe()
            .map_err(|Error| Failure::New("Device.Startup", Error.to_string()))?;
        // The console host runs it without a window.
        let Line = format!(
            "conhost.exe --headless \"{}\" device connect{Extra}",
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
/// What the system is told to keep running while the person is signed in.
#[cfg(any(test, target_os = "macos"))]
fn Agent(Program: &Path, Endpoint: Option<&str>) -> String {
    let Plain = |Text: &str| {
        Text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let Program = Program.to_string_lossy();
    let mut Line = vec![&*Program, "device", "connect"];
    // A refused device address is not tried again and again.
    let Keep = match Endpoint {
        Some(Address) => {
            Line.extend(["--endpoint", Address]);
            "<dict><key>Crashed</key><true/></dict>"
        }
        None => "<true/>",
    };
    let Line: String = Line
        .into_iter()
        .map(|Word| format!("<string>{}</string>", Plain(Word)))
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>{AgentName}</string>
<key>ProgramArguments</key><array>{Line}</array>
<key>RunAtLoad</key><true/>
<key>KeepAlive</key>{Keep}
<key>ThrottleInterval</key><integer>5</integer>
<key>LimitLoadToSessionType</key><string>Aqua</string>
<key>ProcessType</key><string>Interactive</string>
</dict></plist>
"#
    )
}
#[cfg(any(test, target_os = "macos"))]
const AgentName: &str = "armillary-device";
#[cfg(target_os = "macos")]
pub fn StartupAt(On: bool, Endpoint: Option<&str>) -> Result<()> {
    EndpointArguments(Endpoint)?;
    let Failed = |Error: std::io::Error| Failure::New("Device.Startup", Error.to_string());
    let Home =
        std::env::var_os("HOME").ok_or_else(|| Failure::New("File.Home", "No home directory"))?;
    let Folder = Path::new(&Home).join("Library/LaunchAgents");
    let File = Folder.join(format!("{AgentName}.plist"));
    let Seat = format!("gui/{}", rustix::process::getuid().as_raw());
    let Launchctl = || std::process::Command::new("/bin/launchctl");
    let End = || Ran(Launchctl().args(["bootout", &format!("{Seat}/{AgentName}")]));
    if On {
        let Program = std::env::current_exe().map_err(Failed)?;
        std::fs::create_dir_all(&Folder).map_err(Failed)?;
        std::fs::write(&File, Agent(&Program, Endpoint)).map_err(Failed)?;
        // One that runs already would keep its earlier settings.
        drop(End());
        // The system takes a moment to let go of it.
        let Begin = || Ran(Launchctl().args(["bootstrap", &Seat]).arg(&File));
        for _ in 0..20 {
            if Begin().is_ok() {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        Begin()
    } else {
        let Ended = End();
        std::fs::remove_file(&File).map_err(Failed)?;
        Ended
    }
}
#[cfg(not(any(target_os = "macos", windows)))]
pub fn StartupAt(On: bool, Endpoint: Option<&str>) -> Result<()> {
    let Extra = EndpointArguments(Endpoint)?;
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
        let Prevent = if Endpoint.is_some() {
            "RestartPreventExitStatus=1 2\n"
        } else {
            ""
        };
        let Unit = format!(
            "[Unit]\nDescription=Armillary device connection\nAfter=network-online.target\n\n[Service]\nExecStart=\"{}\" device connect{Extra}\nRestart=always\n{Prevent}RestartSec=5\n\n[Install]\nWantedBy=default.target\n",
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

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn AMacIsToldToKeepTheConnection() {
        let Text = Agent(Path::new("/Users/a & b/arml"), None);
        assert!(Text.contains(
            "<array><string>/Users/a &amp; b/arml</string><string>device</string><string>connect</string></array>"
        ));
        assert!(Text.contains("<key>KeepAlive</key><true/>"));
        let Text = Agent(Path::new("/arml"), Some("armillary://x?a=1&b=2"));
        assert!(
            Text.contains("<string>--endpoint</string><string>armillary://x?a=1&amp;b=2</string>")
        );
        assert!(Text.contains("<key>Crashed</key><true/>"));
    }
}
