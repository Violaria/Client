//! The commands of this computer as a place Sessions work in.
use super::Commands::ComputerOperation;
use crate::{
    Locale, Computer,
    Messages::Message as M,
    Output,
    Present::{Role, Text, dim, plain, span},
    Transport::{Client, Failure, Result},
};
use clap::ArgMatches;
use serde_json::json;
use std::{io::IsTerminal, path::Path};

pub(super) async fn execute(
    operation: ComputerOperation,
    arguments: &ArgMatches,
    locale: &Locale,
    server: &str,
    keyFile: &Path,
    jsonMode: bool,
) -> Result<()> {
    if operation == ComputerOperation::Startup {
        let on = super::Arguments::value(arguments, "state")? == "on";
        startup(on)?;
        Output::line(locale.t(if on {
            M::ComputerStartupOn
        } else {
            M::ComputerStartupOff
        }));
        return Ok(());
    }
    let client = Client::new(server, keyFile).await?;
    match operation {
        ComputerOperation::Connect => connect(client, locale, server).await,
        ComputerOperation::List => {
            let list = Computer::ListComputers(&client).await?;
            if jsonMode {
                Output::line(json!(list));
                return Ok(());
            }
            let mut text = Text::default();
            for computer in &list.items {
                let (state, role) = if computer.online {
                    (M::ComputerOnline, Role::Good)
                } else {
                    (M::ComputerOffline, Role::Dim)
                };
                text.row(vec![
                    span(&computer.name, Role::Strong),
                    plain("  "),
                    span(locale.t(state), role),
                    dim(format!("  {}", computer.id)),
                ]);
                for folder in &computer.folders {
                    text.row(vec![plain(format!("  {}", folder.path))]);
                }
            }
            if list.items.is_empty() {
                text.row(vec![dim(locale.t(M::ListEmpty))]);
            }
            Output::show(&text);
            Ok(())
        }
        ComputerOperation::Forget => {
            let id = super::Arguments::value(arguments, "computer")?;
            let list = Computer::ListComputers(&client).await?;
            let found = list
                .items
                .iter()
                .find(|computer| computer.id == id || computer.name == id)
                .ok_or_else(|| Failure::new("computer.notFound", id))?;
            Computer::Forget(&client, &found.id).await?;
            Output::line(locale.t(M::ComputerForgotten { name: &found.name }));
            Ok(())
        }
        ComputerOperation::Startup => Ok(()),
    }
}
/// Keeps this computer connected until the process ends.
async fn connect(client: Client, locale: &Locale, server: &str) -> Result<()> {
    let mut connection = Computer::Connect(client, server)?;
    loop {
        let online = *connection.online.borrow_and_update();
        Output::notice(locale.t(if online {
            M::ComputerConnected { server }
        } else {
            M::ComputerConnecting { server }
        }));
        tokio::select! {
            changed = connection.online.changed() => {
                if changed.is_err() {
                    return Ok(());
                }
            }
            () = super::interrupted() => return Ok(()),
        }
    }
}
/// Asks whether Sessions may work in a folder.
pub(super) fn consent(locale: &Locale, path: &str) -> Result<bool> {
    if !std::io::stderr().is_terminal() {
        return Ok(false);
    }
    Output::prompt(format!("{} [y/N] ", locale.t(M::FolderAllow { path })));
    let mut line = String::new();
    std::io::stdin()
        .read_line(&mut line)
        .map_err(|error| Failure::new("file.terminal", error.to_string()))?;
    let allowed = line.trim().eq_ignore_ascii_case("y");
    if allowed {
        Computer::Allow(path)?;
    }
    Ok(allowed)
}
fn ran(command: &mut std::process::Command) -> Result<()> {
    let failed = |message: String| Failure::new("computer.startup", message);
    let output = command
        .output()
        .map_err(|error| failed(error.to_string()))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(failed(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ))
    }
}
/// Starts the connection when the operator signs in to this computer.
#[cfg(windows)]
fn startup(on: bool) -> Result<()> {
    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    let mut command = std::process::Command::new("reg");
    if on {
        let program = std::env::current_exe()
            .map_err(|error| Failure::new("computer.startup", error.to_string()))?;
        // The console host runs it without a window.
        let line = format!(
            "conhost.exe --headless \"{}\" computer connect",
            program.display()
        );
        command.args([
            "add",
            KEY,
            "/v",
            "Armillary",
            "/t",
            "REG_SZ",
            "/d",
            &line,
            "/f",
        ]);
    } else {
        command.args(["delete", KEY, "/v", "Armillary", "/f"]);
    }
    ran(&mut command)
}
#[cfg(not(windows))]
fn startup(on: bool) -> Result<()> {
    let failed = |error: std::io::Error| Failure::new("computer.startup", error.to_string());
    const UNIT: &str = "armillary-computer.service";
    let directory = super::State::configHome()?
        .parent()
        .ok_or_else(|| Failure::new("file.home", "No configuration directory"))?
        .join("systemd/user");
    let systemctl = || {
        let mut command = std::process::Command::new("systemctl");
        command.arg("--user");
        command
    };
    if on {
        let program = std::env::current_exe().map_err(failed)?;
        std::fs::create_dir_all(&directory).map_err(failed)?;
        let unit = format!(
            "[Unit]\nDescription=Armillary computer connection\nAfter=network-online.target\n\n[Service]\nExecStart=\"{}\" computer connect\nRestart=always\nRestartSec=5\n\n[Install]\nWantedBy=default.target\n",
            program.display()
        );
        std::fs::write(directory.join(UNIT), unit).map_err(failed)?;
        ran(systemctl().arg("daemon-reload"))?;
        ran(systemctl().args(["enable", "--now", UNIT]))
    } else {
        ran(systemctl().args(["disable", "--now", UNIT]))?;
        std::fs::remove_file(directory.join(UNIT)).map_err(failed)
    }
}
