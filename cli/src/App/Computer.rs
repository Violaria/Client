//! The commands of this computer as a place Sessions work in.
use super::Commands::ComputerOperation;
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
    JsonMode: bool,
) -> Result<()> {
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
        ComputerOperation::Startup => Ok(()),
    }
}
/// Keeps this computer connected until the process ends.
async fn Connect(Client: Client, Locale: &Locale, Server: &str) -> Result<()> {
    let mut Connection = Computer::Connect(Client, Server)?;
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
