//! The commands of this device as a place Sessions work in.
use super::{
    Commands::DeviceOperation,
    State::{Settings, UpdateSettings},
};
use crate::{
    Device, Locale,
    Messages::Message as M,
    Output,
    Present::{Dim, Plain, Role, Span, Text},
    Transport::{Client, Failure, Result},
};
use ArmillaryProtocol::{DeviceMembership, DeviceView, TransferMode, TransferState};
use clap::ArgMatches;
use serde_json::json;
use std::{io::IsTerminal, path::Path};
use unicode_width::UnicodeWidthStr;

pub(super) async fn Execute(
    Operation: DeviceOperation,
    Arguments: &ArgMatches,
    Locale: &Locale,
    Server: &str,
    KeyFile: &Path,
    Settings: &mut Settings,
    JsonMode: bool,
) -> Result<()> {
    if Operation == DeviceOperation::Background {
        let On = super::Arguments::Value(Arguments, "State")? == "On";
        UpdateSettings(Settings, |Fresh| Fresh.BackgroundConnection = Some(On))?;
        if On {
            StartBackground(Server, Some(KeyFile))?;
        }
        Output::Line(Locale.T(if On {
            M::DeviceBackgroundOn
        } else {
            M::DeviceBackgroundOff
        }));
        return Ok(());
    }
    if Operation == DeviceOperation::ShellAccess {
        let On = super::Arguments::Value(Arguments, "State")? == "On";
        Device::SetShellAccess(On)?;
        Output::Line(Locale.T(if On {
            M::DeviceShellAccessOn
        } else {
            M::DeviceShellAccessOff
        }));
        return Ok(());
    }
    if Operation == DeviceOperation::Startup {
        let On = super::Arguments::Value(Arguments, "State")? == "On";
        Startup(On)?;
        Output::Line(Locale.T(if On {
            M::DeviceStartupOn
        } else {
            M::DeviceStartupOff
        }));
        return Ok(());
    }
    if Operation == DeviceOperation::AddProgram {
        let Name = super::Arguments::Value(Arguments, "Name")?;
        let Path = super::Arguments::Value(Arguments, "Path")?;
        let Program = Device::Register(&Name, &Path)?;
        if JsonMode {
            Output::Line(json!(Program));
        } else {
            Output::Line(Locale.T(M::DeviceProgramRegistered {
                Name: &Program.Name,
                Path: &Program.Path,
            }));
        }
        return Ok(());
    }
    if Operation == DeviceOperation::RemoveProgram {
        let Name = super::Arguments::Value(Arguments, "Name")?;
        if !Device::Unregister(&Name)? {
            return Err(Failure::New("Execution.NotFound", Name));
        }
        Output::Line(Locale.T(M::DeviceProgramRemoved { Name: &Name }));
        return Ok(());
    }
    if Operation == DeviceOperation::TransferPort {
        if let Some(Given) = Arguments.get_one::<String>("Port") {
            let Port = Given
                .trim()
                .parse::<u16>()
                .map_err(|_| Failure::New("Request.Invalid", format!("{Given} is not a port")))?;
            Device::SetTransferPort(Some(Port))?;
        }
        let (Port, _) = Device::Reachable()?;
        if JsonMode {
            Output::Line(json!({"TransferPort": Port}));
        } else {
            Output::Line(match Port {
                Some(Port) => Locale.T(M::DeviceTransferPortSet {
                    Port: &Port.to_string(),
                }),
                None => Locale.T(M::DeviceTransferPortAny),
            });
        }
        return Ok(());
    }
    if Operation == DeviceOperation::AddAddress {
        let Address = Device::RegisterAddress(super::Arguments::Value(Arguments, "Address")?)?;
        if JsonMode {
            Output::Line(json!({"Address": Address}));
        } else {
            Output::Line(Locale.T(M::DeviceAddressRegistered { Address: &Address }));
        }
        return Ok(());
    }
    if Operation == DeviceOperation::RemoveAddress {
        let Address = super::Arguments::Value(Arguments, "Address")?;
        if !Device::UnregisterAddress(Address)? {
            return Err(Failure::New(
                "Request.Invalid",
                Locale.T(M::DeviceAddressMissing { Address }),
            ));
        }
        Output::Line(Locale.T(M::DeviceAddressRemoved { Address }));
        return Ok(());
    }
    if Operation == DeviceOperation::Addresses {
        let (Port, Registered) = Device::Reachable()?;
        let Interfaces: Vec<String> = ArmillaryClient::DeviceTransfers::Interfaces()
            .into_iter()
            .map(|Address| Address.to_string())
            .collect();
        if JsonMode {
            Output::Line(json!({
                "TransferPort": Port,
                "Interfaces": Interfaces,
                "Addresses": Registered,
            }));
            return Ok(());
        }
        let mut Text = Text::default();
        Text.Row(vec![Dim(match Port {
            Some(Port) => Locale.T(M::DeviceTransferPortSet {
                Port: &Port.to_string(),
            }),
            None => Locale.T(M::DeviceTransferPortAny),
        })]);
        let Interface = Locale.T(M::DeviceAddressInterface);
        let Kept = Locale.T(M::DeviceAddressRegisteredKind);
        for Address in &Interfaces {
            Text.Row(vec![
                Plain(format!("  {Address}")),
                Dim(format!("  {Interface}")),
            ]);
        }
        for Address in &Registered {
            Text.Row(vec![
                Span(format!("  {Address}"), Role::Strong),
                Dim(format!("  {Kept}")),
            ]);
        }
        Output::Show(&Text);
        return Ok(());
    }
    if Operation == DeviceOperation::Programs {
        let Programs = Device::Programs()?;
        // Whether the Host allows each, when it can be asked.
        let Allowed = match Client::New(Server, KeyFile).await {
            Ok(Client) => {
                let Id = Device::Identity(&Client).ok().flatten();
                Device::ListDevices(&Client)
                    .await
                    .ok()
                    .and_then(|List| {
                        List.Items
                            .into_iter()
                            .find(|View| Some(&View.Id) == Id.as_ref())
                    })
                    .map(|View| View.Programs)
            }
            Err(_) => None,
        };
        if JsonMode {
            Output::Line(json!({"Programs": Programs, "Host": Allowed}));
            return Ok(());
        }
        let mut Text = Text::default();
        for Program in &Programs {
            let State = Allowed.as_ref().map(|Listed| {
                Listed.iter().any(|Entry| {
                    Entry.Name == Program.Name && Entry.Sha256 == Program.Sha256 && Entry.Allowed
                })
            });
            let mut Row = vec![
                Span(&Program.Name, Role::Strong),
                Plain(format!("  {}", Program.Path)),
                Dim(format!("  {:.12}", Program.Sha256)),
            ];
            if Program.Interpreter {
                Row.push(Dim(format!("  {}", Locale.T(M::DeviceProgramInterpreter))));
            }
            match State {
                Some(true) => Row.push(Span(
                    format!("  {}", Locale.T(M::DeviceProgramAllowed)),
                    Role::Good,
                )),
                Some(false) => Row.push(Dim(format!("  {}", Locale.T(M::DeviceProgramNotAllowed)))),
                None => {}
            }
            Text.Row(Row);
        }
        if Programs.is_empty() {
            Text.Row(vec![Dim(Locale.T(M::ListEmpty))]);
        }
        Output::Show(&Text);
        return Ok(());
    }
    let Client = Client::New(Server, KeyFile).await?;
    let Given = |Key: &str| Arguments.get_one::<String>(Key).map(String::as_str);
    match Operation {
        DeviceOperation::Shell => {
            super::Shell::Open(
                &Client,
                Locale,
                Given("Device"),
                Given("Cwd"),
                Given("Program"),
                Given("Attach"),
            )
            .await
        }
        DeviceOperation::Shells => {
            super::Shell::List(&Client, Locale, Given("Device"), JsonMode).await
        }
        DeviceOperation::Connect if Arguments.get_flag("Background") => {
            KeepConnected(Client, Server, KeyFile).await
        }
        DeviceOperation::Connect => Connect(Client, Locale, Server).await,
        DeviceOperation::Join => {
            let View = Device::Join(&Client, Arguments.get_flag("New")).await?;
            if JsonMode {
                Output::Line(json!(View));
            } else {
                Output::Line(Locale.T(M::DeviceJoined {
                    Name: &View.Name,
                    Number: &View.Number.to_string(),
                }));
            }
            Ok(())
        }
        DeviceOperation::Revoke => {
            let Found = Named(&Client, &super::Arguments::Value(Arguments, "Device")?).await?;
            let View = Device::Revoke(&Client, &Found.Id).await?;
            if JsonMode {
                Output::Line(json!(View));
            } else {
                Output::Line(Locale.T(M::DeviceRevoked { Name: &View.Name }));
            }
            Ok(())
        }
        DeviceOperation::List => {
            let List = Device::ListDevices(&Client).await?;
            if JsonMode {
                Output::Line(json!(List));
                return Ok(());
            }
            let mut Text = Text::default();
            for Device in &List.Items {
                let (State, Role) = match Device.Membership {
                    DeviceMembership::Revoked => (M::DeviceMembershipRevoked, Role::Bad),
                    DeviceMembership::Expired => (M::DeviceMembershipExpired, Role::Warn),
                    DeviceMembership::Active if Device.Online => (M::DeviceOnline, Role::Good),
                    DeviceMembership::Active => (M::DeviceOffline, Role::Dim),
                };
                Text.Row(vec![
                    Dim(format!("#{}  ", Device.Number)),
                    Span(&Device.Name, Role::Strong),
                    Plain("  "),
                    Span(Locale.T(State), Role),
                    Dim(format!("  {}", Device.Id)),
                ]);
                if let Some(Capabilities) = &Device.Capabilities {
                    // Hardware as a table: names in one column, amounts in another.
                    let mut Specs: Vec<(String, String)> = vec![];
                    if let Some(Cpus) = Capabilities.Cpus {
                        Specs.push((
                            Locale.T(M::DeviceSpecCpu),
                            Locale.T(M::DeviceSpecThreads { Count: Cpus }),
                        ));
                    }
                    if let Some(Memory) = Capabilities.MemoryBytes {
                        Specs.push((Locale.T(M::DeviceSpecMemory), Gibibytes(Memory)));
                    }
                    for Gpu in &Capabilities.Gpus {
                        let Model = Gpu.Model.trim_start_matches("NVIDIA ");
                        Specs.push((
                            Model.trim_start_matches("GeForce ").to_owned(),
                            Gpu.MemoryBytes.map(Gibibytes).unwrap_or_default(),
                        ));
                    }
                    let Names = Specs
                        .iter()
                        .map(|(Name, _)| Name.width())
                        .max()
                        .unwrap_or(0);
                    let Amounts = Specs
                        .iter()
                        .map(|(_, Amount)| Amount.width())
                        .max()
                        .unwrap_or(0);
                    for (Name, Amount) in &Specs {
                        Text.Row(vec![
                            Plain(format!("  {Name}{}", " ".repeat(Names - Name.width()))),
                            Dim(format!(
                                "  {}{Amount}",
                                " ".repeat(Amounts - Amount.width())
                            )),
                        ]);
                    }
                }
                for Folder in &Device.Folders {
                    Text.Row(vec![Plain(format!("  {}", Folder.Path))]);
                }
                let Allowed: Vec<&str> = Device
                    .Programs
                    .iter()
                    .filter(|Program| Program.Allowed)
                    .map(|Program| Program.Name.as_str())
                    .collect();
                if !Allowed.is_empty() {
                    Text.Row(vec![Dim(format!(
                        "  {}",
                        Locale.T(M::DeviceAllowedPrograms {
                            Programs: &Allowed.join(", ")
                        })
                    ))]);
                }
                if Device.Jobs > 0 {
                    Text.Row(vec![Dim(format!(
                        "  {}",
                        Locale.T(M::DeviceRunningJobs { Count: Device.Jobs })
                    ))]);
                }
            }
            if List.Items.is_empty() {
                Text.Row(vec![Dim(Locale.T(M::ListEmpty))]);
            }
            Output::Show(&Text);
            Ok(())
        }
        DeviceOperation::Transfers => {
            let List = Device::ListTransfers(&Client).await?;
            if JsonMode {
                Output::Line(json!(List));
                return Ok(());
            }
            let mut Text = Text::default();
            for Transfer in &List.Items {
                let (State, Role) = match Transfer.State {
                    TransferState::Running => (M::TransferStateRunning, Role::Warn),
                    TransferState::Completed => (M::TransferStateCompleted, Role::Good),
                    TransferState::Failed => (M::TransferStateFailed, Role::Bad),
                    TransferState::Cancelled => (M::TransferStateCancelled, Role::Dim),
                    TransferState::Expired => (M::TransferStateExpired, Role::Bad),
                };
                let Mode = match (&Transfer.Mode, &Transfer.Endpoint) {
                    (TransferMode::Direct, Some(Endpoint)) => {
                        Locale.T(M::TransferDirect { Endpoint })
                    }
                    (TransferMode::Direct, None) if Transfer.State == TransferState::Running => {
                        Locale.T(M::TransferDirectTrying)
                    }
                    (TransferMode::Direct, None) => Locale.T(M::TransferDirectPlain),
                    (TransferMode::Relay, _) => Locale.T(M::TransferRelay),
                    (TransferMode::Bridge, _) => Locale.T(M::TransferBridge),
                };
                Text.Row(vec![
                    Span(Locale.T(State), Role),
                    Dim(format!(
                        "  {}  {}",
                        Locale.T(M::TransferProgress {
                            Done: &Size(Transfer.DeliveredBytes),
                            Total: &Size(Transfer.Bytes),
                        }),
                        Mode
                    )),
                    Dim(format!("  {}", Transfer.Id)),
                ]);
                Text.Row(vec![Plain(format!(
                    "  #{} {}:{}  →  #{} {}:{}",
                    Transfer.From.Number,
                    Transfer.From.Name,
                    Transfer.From.Path,
                    Transfer.To.Number,
                    Transfer.To.Name,
                    Transfer.To.Path
                ))]);
            }
            if List.Items.is_empty() {
                Text.Row(vec![Dim(Locale.T(M::ListEmpty))]);
            }
            Output::Show(&Text);
            Ok(())
        }
        DeviceOperation::Rename => {
            let Name = super::Arguments::Value(Arguments, "Name")?;
            let View = Device::Rename(&Client, &Name).await?;
            if JsonMode {
                Output::Line(json!(View));
            } else {
                Output::Line(Locale.T(M::DeviceRenamed { Name: &View.Name }));
            }
            Ok(())
        }
        DeviceOperation::Forget => {
            let Found = Named(&Client, &super::Arguments::Value(Arguments, "Device")?).await?;
            Device::Forget(&Client, &Found.Id).await?;
            Output::Line(Locale.T(M::DeviceForgotten { Name: &Found.Name }));
            Ok(())
        }
        DeviceOperation::Startup
        | DeviceOperation::Background
        | DeviceOperation::AddProgram
        | DeviceOperation::RemoveProgram
        | DeviceOperation::Programs
        | DeviceOperation::TransferPort
        | DeviceOperation::AddAddress
        | DeviceOperation::RemoveAddress
        | DeviceOperation::Addresses
        | DeviceOperation::ShellAccess => Ok(()),
    }
}
/// A size in the largest binary unit it reaches.
fn Size(Bytes: u64) -> String {
    let Units = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut Value = Bytes as f64;
    let mut Unit = 0;
    while Value >= 1024.0 && Unit + 1 < Units.len() {
        Value /= 1024.0;
        Unit += 1;
    }
    if Unit == 0 {
        format!("{Bytes} B")
    } else {
        format!("{Value:.1} {}", Units[Unit])
    }
}
/// A size in GiB, as devices state memory.
fn Gibibytes(Bytes: u64) -> String {
    format!("{:.0} GiB", Bytes as f64 / 1_073_741_824.0)
}
/// The device a reference names: its ID, its number as `#N`, or its name.
async fn Named(Client: &Client, Reference: &str) -> Result<DeviceView> {
    let Number = Reference
        .strip_prefix('#')
        .and_then(|Number| Number.parse::<u64>().ok());
    Device::ListDevices(Client)
        .await?
        .Items
        .into_iter()
        .find(|Device| {
            Device.Id == Reference
                || Some(Device.Number) == Number
                || Device.Name.eq_ignore_ascii_case(Reference)
        })
        .ok_or_else(|| Failure::New("Device.NotFound", Reference))
}
/// Keeps this device connected until the process ends.
async fn Connect(Client: Client, Locale: &Locale, Server: &str) -> Result<()> {
    // This process is the background one for as long as it runs, when there is none.
    let _Background = Device::Background::Take(Server)?;
    let mut Connection = Device::Connect(Client, Server, false)?;
    loop {
        let Online = *Connection.Online.borrow_and_update();
        let Excluded = Connection.Excluded.borrow_and_update().clone();
        Output::Notice(match Excluded {
            Some(Error) => Locale.Error(&Error, Server),
            None => Locale.T(if Online {
                M::DeviceConnected { Server }
            } else {
                M::DeviceConnecting { Server }
            }),
        });
        tokio::select! {
            Changed = Connection.Online.changed() => {
                if Changed.is_err() {
                    return Ok(());
                }
            }
            Changed = Connection.Excluded.changed() => {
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

/// Connects this device for the interface, through the background process unless it is turned off.
pub(super) fn Hold(
    Client: Client,
    Server: &str,
    KeyFile: Option<&Path>,
    Settings: &Settings,
) -> Result<Device::Connection> {
    let Wanted = Settings.BackgroundConnection != Some(false)
        && std::env::var(BackgroundVariable).as_deref() != Ok("Off");
    let Started = Wanted
        && match StartBackground(Server, KeyFile) {
            Ok(()) => true,
            // The interface then connects this device itself.
            Err(Error) => {
                super::Client::Record("device background", &Error)?;
                false
            }
        };
    Device::Connect(Client, Server, Started)
}
/// Starts the background process, unless there is one.
fn StartBackground(Server: &str, KeyFile: Option<&Path>) -> Result<()> {
    if Device::Background::Take(Server)?.is_none() {
        return Ok(());
    }
    let Failed = |Error: std::io::Error| Failure::New("Device.Background", Error.to_string());
    let Program = super::Update::Program()
        .ok_or_else(|| Failure::New("Device.Background", "The place of the program is unknown"))?;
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
/// The background process: keeps this device connected until the operator turns it off.
/// A newer program or another key is taken over by a process that replaces this one.
async fn KeepConnected(Client: Client, Server: &str, KeyFile: &Path) -> Result<()> {
    let Some(Background) = Device::Background::Take(Server)? else {
        return Ok(());
    };
    let Stamp = |Path: Option<&Path>| {
        let Known = std::fs::metadata(Path?).ok()?;
        Some((Known.len(), Known.modified().ok()?))
    };
    let Files = || Stamp(super::Update::Program()).zip(Stamp(Some(KeyFile)));
    let Started = Files();
    let mut Last = Started;
    let Connection = Device::Connect(Client, Server, false)?;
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
        Device::Allow(Path)?;
    }
    Ok(Allowed)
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
fn Startup(On: bool) -> Result<()> {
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
fn Startup(On: bool) -> Result<()> {
    let Failed = |Error: std::io::Error| Failure::New("Device.Startup", Error.to_string());
    const UnitName: &str = "armillary-device.service";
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
