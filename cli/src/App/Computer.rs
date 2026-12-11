//! The commands of this computer as a place Sessions work in.
use super::{
    Commands::ComputerOperation,
    State::{Settings, UpdateSettings},
};
use crate::{
    Computer, Locale,
    Messages::Message as M,
    Output,
    Present::{Dim, Plain, Role, Span, Text},
    Transport::{Client, Failure, Result},
};
use clap::ArgMatches;
use serde_json::json;
use std::{io::IsTerminal, path::Path};

pub(super) async fn Execute(
    Operation: ComputerOperation,
    Arguments: &ArgMatches,
    Locale: &Locale,
    Server: &str,
    KeyFile: &Path,
    Settings: &mut Settings,
    JsonMode: bool,
) -> Result<()> {
    if Operation == ComputerOperation::Background {
        let On = super::Arguments::Value(Arguments, "State")? == "On";
        UpdateSettings(Settings, |Fresh| Fresh.BackgroundConnection = Some(On))?;
        if On {
            StartBackground(Server, Some(KeyFile))?;
        }
        Output::Line(Locale.T(if On {
            M::ComputerBackgroundOn
        } else {
            M::ComputerBackgroundOff
        }));
        return Ok(());
    }
    if Operation == ComputerOperation::Startup {
        let On = super::Arguments::Value(Arguments, "State")? == "On";
        Startup(On)?;
        Output::Line(Locale.T(if On {
            M::ComputerStartupOn
        } else {
            M::ComputerStartupOff
        }));
        return Ok(());
    }
    let Client = Client::New(Server, KeyFile).await?;
    match Operation {
        ComputerOperation::Connect if Arguments.get_flag("Background") => {
            KeepConnected(Client, Server, KeyFile).await
        }
        ComputerOperation::Connect => Connect(Client, Locale, Server).await,
        ComputerOperation::List => {
            let List = Computer::ListComputers(&Client).await?;
            if JsonMode {
                Output::Line(json!(List));
                return Ok(());
            }
            let mut Text = Text::default();
            for Computer in &List.Items {
                let (State, Role) = if Computer.Online {
                    (M::ComputerOnline, Role::Good)
                } else {
                    (M::ComputerOffline, Role::Dim)
                };
                Text.Row(vec![
                    Span(&Computer.Name, Role::Strong),
                    Plain("  "),
                    Span(Locale.T(State), Role),
                    Dim(format!("  {}", Computer.Id)),
                ]);
                for Folder in &Computer.Folders {
                    Text.Row(vec![Plain(format!("  {}", Folder.Path))]);
                }
            }
            if List.Items.is_empty() {
                Text.Row(vec![Dim(Locale.T(M::ListEmpty))]);
            }
            Output::Show(&Text);
            Ok(())
        }
        ComputerOperation::Forget => {
            let Id = super::Arguments::Value(Arguments, "Computer")?;
            let List = Computer::ListComputers(&Client).await?;
            let Found = List
                .Items
                .iter()
                .find(|Computer| Computer.Id == Id || Computer.Name == Id)
                .ok_or_else(|| Failure::New("Computer.NotFound", Id))?;
            Computer::Forget(&Client, &Found.Id).await?;
            Output::Line(Locale.T(M::ComputerForgotten { Name: &Found.Name }));
            Ok(())
        }
        ComputerOperation::Startup | ComputerOperation::Background => Ok(()),
    }
}
/// Keeps this computer connected until the process ends.
async fn Connect(Client: Client, Locale: &Locale, Server: &str) -> Result<()> {
    // This process is the background one for as long as it runs, when there is none.
    let _Background = Computer::Background::Take(Server)?;
    let mut Connection = Computer::Connect(Client, Server, false)?;
    loop {
        let Online = *Connection.Online.borrow_and_update();
        Output::Notice(Locale.T(if Online {
            M::ComputerConnected { Server }
        } else {
            M::ComputerConnecting { Server }
        }));
        tokio::select! {
            Changed = Connection.Online.changed() => {
                if Changed.is_err() {
                    return Ok(());
                }
            }
            () = super::Interrupted() => return Ok(()),
        }
    }
}
/// Set to `Off`, keeps the interface from leaving a background process.
pub(super) const BackgroundVariable: &str = "ARMILLARY_BACKGROUND";
/// Between two looks at what ends the background process.
const BackgroundCheck: std::time::Duration = std::time::Duration::from_secs(5);

/// Connects this computer for the interface, through the background process unless it is turned off.
pub(super) fn Hold(
    Client: Client,
    Server: &str,
    KeyFile: Option<&Path>,
    Settings: &Settings,
) -> Result<Computer::Connection> {
    let Wanted = Settings.BackgroundConnection != Some(false)
        && std::env::var(BackgroundVariable).as_deref() != Ok("Off");
    let Started = Wanted
        && match StartBackground(Server, KeyFile) {
            Ok(()) => true,
            // The interface then connects this computer itself.
            Err(Error) => {
                super::Client::Record("computer background", &Error)?;
                false
            }
        };
    Computer::Connect(Client, Server, Started)
}
/// Starts the background process, unless there is one.
fn StartBackground(Server: &str, KeyFile: Option<&Path>) -> Result<()> {
    if Computer::Background::Take(Server)?.is_none() {
        return Ok(());
    }
    let Failed = |Error: std::io::Error| Failure::New("Computer.Background", Error.to_string());
    let Program = super::Update::Program().ok_or_else(|| {
        Failure::New("Computer.Background", "The place of the program is unknown")
    })?;
    let mut Command = std::process::Command::new(Program);
    Command.args(["--Server", Server]);
    if let Some(KeyFile) = KeyFile {
        Command
            .arg("--KeyFile")
            .arg(std::path::absolute(KeyFile).map_err(Failed)?);
    }
    Command
        .args(["Computer", "Connect", "--Background"])
        // The folder the interface was started in stays free to be moved or deleted.
        .current_dir(super::State::StateHome()?)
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
/// The background process: keeps this computer connected until the operator turns it off.
/// A newer program or another key is taken over by a process that replaces this one.
async fn KeepConnected(Client: Client, Server: &str, KeyFile: &Path) -> Result<()> {
    let Some(Background) = Computer::Background::Take(Server)? else {
        return Ok(());
    };
    let Stamp = |Path: Option<&Path>| {
        let Known = std::fs::metadata(Path?).ok()?;
        Some((Known.len(), Known.modified().ok()?))
    };
    let Files = || Stamp(super::Update::Program()).zip(Stamp(Some(KeyFile)));
    let Started = Files();
    let mut Last = Started;
    let Connection = Computer::Connect(Client, Server, false)?;
    let mut Period = tokio::time::interval(BackgroundCheck);
    loop {
        tokio::select! {
            _ = Period.tick() => {}
            () = super::Interrupted() => return Ok(()),
        }
        let Off = super::State::LoadSettings()
            .is_ok_and(|Settings| Settings.BackgroundConnection == Some(false));
        let Now = Files();
        // A file that is still being written differs from one look to the next.
        let Replaced = Now.is_some() && Now != Started && Now == Last;
        Last = Now;
        if (Off || Replaced) && Connection.Idle() {
            drop(Connection);
            drop(Background);
            return if Off {
                Ok(())
            } else {
                StartBackground(Server, Some(KeyFile))
            };
        }
    }
}
/// Asks whether Sessions may work in a folder.
pub(super) fn Consent(Locale: &Locale, Path: &str) -> Result<bool> {
    if !std::io::stderr().is_terminal() {
        return Ok(false);
    }
    Output::Prompt(format!("{} [y/N] ", Locale.T(M::FolderAllow { Path })));
    let mut Line = String::new();
    std::io::stdin()
        .read_line(&mut Line)
        .map_err(|Error| Failure::New("File.Terminal", Error.to_string()))?;
    let Allowed = Line.trim().eq_ignore_ascii_case("y");
    if Allowed {
        Computer::Allow(Path)?;
    }
    Ok(Allowed)
}
fn Ran(Command: &mut std::process::Command) -> Result<()> {
    let Failed = |Message: String| Failure::New("Computer.Startup", Message);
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
/// Starts the connection when the operator signs in to this computer.
#[cfg(windows)]
fn Startup(On: bool) -> Result<()> {
    const Key: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    let mut Command = std::process::Command::new("reg");
    if On {
        let Program = std::env::current_exe()
            .map_err(|Error| Failure::New("Computer.Startup", Error.to_string()))?;
        // The console host runs it without a window.
        let Line = format!(
            "conhost.exe --headless \"{}\" computer connect",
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
fn Startup(On: bool) -> Result<()> {
    let Failed = |Error: std::io::Error| Failure::New("Computer.Startup", Error.to_string());
    const UnitName: &str = "armillary-computer.service";
    let Directory = super::State::ConfigHome()?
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
            "[Unit]\nDescription=Armillary computer connection\nAfter=network-online.target\n\n[Service]\nExecStart=\"{}\" computer connect\nRestart=always\nRestartSec=5\n\n[Install]\nWantedBy=default.target\n",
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
