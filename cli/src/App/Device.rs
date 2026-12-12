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
use ArmillaryProtocol::{
    DeviceDiskKind, DeviceMembership, DeviceMemory, DeviceMemoryModule, DeviceView, TransferMode,
    TransferState,
};
use clap::ArgMatches;
use serde_json::json;
use std::{io::IsTerminal, path::Path};
use unicode_width::UnicodeWidthStr;

pub(super) async fn Dedicated(
    Operation: DeviceOperation,
    Arguments: &ArgMatches,
    Locale: &Locale,
    Endpoint: &str,
    JsonMode: bool,
) -> Result<()> {
    use ArmillaryClientCore::Platform::Background;
    use Device::Enrollment::{Enroll, GrantInput, Paired};
    match Operation {
        DeviceOperation::Verify => {
            let Trust = super::Arguments::Value(Arguments, "TrustFile")?;
            let Verified = Device::Enrollment::Verify(Endpoint, Path::new(Trust)).await?;
            if JsonMode {
                Output::Line(json!(Verified));
            } else {
                let Carrier = if Verified.ProxyTlsVerified {
                    "WSS"
                } else {
                    "TCP"
                };
                Output::Line(Locale.T(M::DeviceProof {
                    Host: &Verified.HostId,
                    Carrier,
                    Tls: &Verified.TlsVersion,
                    Group: &Verified.KeyExchange,
                }));
            }
            Ok(())
        }
        DeviceOperation::Join => {
            let Trust = super::Arguments::Value(Arguments, "TrustFile")?;
            let Grant = match Arguments.get_one::<String>("PairingFile") {
                Some(File) => GrantInput::File(Path::new(File)),
                None => GrantInput::Hidden(crate::Gateway::ReadSecret(None, false, Locale)?),
            };
            let View = Enroll(
                Endpoint,
                Path::new(Trust),
                Grant,
                Arguments
                    .get_one::<String>("FromServer")
                    .map(String::as_str),
            )
            .await?;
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
        DeviceOperation::Connect => {
            if let Some(Previous) = Arguments.get_one::<String>("FromEndpoint") {
                let Trust = super::Arguments::Value(Arguments, "TrustFile")?;
                Device::Enrollment::Switch(Previous, Endpoint, Path::new(Trust)).await?;
            }
            let (Member, Identity) = Paired(Endpoint)?;
            let Silent = Arguments.get_flag("Background");
            let _Background = Device::Background::Take(&Identity)?
                .ok_or_else(|| Failure::New("Device.InUse", "Connection already active"))?;
            let mut Connection = Device::Connect(Member, &Identity, false)?;
            let mut Check = tokio::time::interval(BackgroundCheck);
            let mut Last = None;
            loop {
                if let Some(Error) = Connection.Excluded.borrow_and_update().clone() {
                    return Err(Error);
                }
                let Online = *Connection.Online.borrow_and_update();
                if !Silent && Last != Some(Online) {
                    Output::Notice(Locale.T(if Online {
                        M::DeviceConnected { Server: Endpoint }
                    } else {
                        M::DeviceConnecting { Server: Endpoint }
                    }));
                    Last = Some(Online);
                }
                tokio::select! {
                    Changed = Connection.Online.changed() => {
                        if Changed.is_err() {
                            return match Connection.Excluded.borrow().clone() {
                                Some(Error) => Err(Error),
                                None => Err(Failure::New("Connection.Task", "Device worker ended")),
                            };
                        }
                    },
                    _ = Connection.Excluded.changed() => {},
                    _ = Check.tick(), if Silent => {
                        if !Device::Background::MemberEnabled(&Identity)? && Connection.Idle() {
                            return Ok(());
                        }
                    }
                    () = super::Interrupted() => return Ok(()),
                }
            }
        }
        DeviceOperation::Background | DeviceOperation::Startup => {
            let On = super::Arguments::Value(Arguments, "State")? == "On";
            if Operation == DeviceOperation::Startup {
                if On {
                    Paired(Endpoint)?;
                }
                Background::StartupAt(On, Some(Endpoint))?;
                Output::Line(Locale.T(if On {
                    M::DeviceStartupOn
                } else {
                    M::DeviceStartupOff
                }));
            } else {
                let (_, Identity) = Paired(Endpoint)?;
                Device::Background::EnableMember(&Identity, On)?;
                if On {
                    let Program = super::Update::Program().ok_or_else(|| {
                        Failure::New("Device.Background", "Program location unavailable")
                    })?;
                    Background::StartAt(Program, Endpoint)?;
                }
                Output::Line(Locale.T(if On {
                    M::DeviceBackgroundOn
                } else {
                    M::DeviceBackgroundOff
                }));
            }
            Ok(())
        }
        _ => Err(Failure::New(
            "Device.PairingInput",
            "Unexpected endpoint option",
        )),
    }
}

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
        let Interfaces: Vec<String> = ArmillaryClientCore::DeviceTransfers::Interfaces()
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
    Manage(Operation, Arguments, Locale, Server, KeyFile, JsonMode).await
}

async fn Manage(
    Operation: DeviceOperation,
    Arguments: &ArgMatches,
    Locale: &Locale,
    Server: &str,
    KeyFile: &Path,
    JsonMode: bool,
) -> Result<()> {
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
        DeviceOperation::IssuePairing => {
            let File = super::Arguments::Value(Arguments, "File")?;
            let Issued = Device::Pairing::Issue(&Client, Path::new(File), Given("Rejoin")).await?;
            if JsonMode {
                Output::Line(json!(Issued));
            } else {
                Output::Line(Locale.T(M::DeviceGrantCreated {
                    Id: &Issued.PairingId,
                    Expiry: &Issued.ExpiresAt,
                }));
            }
            Ok(())
        }
        DeviceOperation::RevokePairing => {
            let Id = super::Arguments::Value(Arguments, "PairingId")?;
            let Revoked = Device::Pairing::Revoke(&Client, Id).await?;
            if JsonMode {
                Output::Line(json!(Revoked));
            } else {
                Output::Line(Locale.T(M::DeviceGrantRevoked {
                    Id: &Revoked.PairingId,
                }));
            }
            Ok(())
        }
        DeviceOperation::Verify => Err(Failure::New(
            "Device.PairingInput",
            "Expected a device endpoint",
        )),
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
        DeviceOperation::Sandbox => Sandbox(&Client, Arguments, Locale, JsonMode).await,
        DeviceOperation::Sandboxes => ShowSandboxes(&Client, Locale, JsonMode).await,
        DeviceOperation::Connections => ShowConnections(&Client, Locale, JsonMode).await,
        DeviceOperation::List => ShowDevices(&Client, Locale, JsonMode).await,
        DeviceOperation::Transfers => ShowTransfers(&Client, Locale, JsonMode).await,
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

async fn ShowSandboxes(Client: &Client, Locale: &Locale, JsonMode: bool) -> Result<()> {
    use ArmillaryProtocol::SandboxConnection;
    if !crate::Registry::Feature::SandboxInventory.ProvidedBy(&Client.Discover().await?) {
        return Err(Failure::Unsupported(
            "Sandbox.Unsupported",
            Locale.T(M::SandboxUnsupported),
        ));
    }
    let List = Device::ListSandboxes(Client).await?;
    if JsonMode {
        Output::Line(json!(List));
        return Ok(());
    }
    let mut Text = Text::default();
    Text.Row(vec![Span(Locale.T(M::SandboxInventory), Role::Strong)]);
    for Guest in &List.Items {
        let (State, Role) = match Guest.Connection {
            SandboxConnection::Online => (M::SandboxOnline, Role::Good),
            SandboxConnection::Offline => (M::SandboxOffline, Role::Dim),
            SandboxConnection::Inactive => (M::SandboxInactive, Role::Warn),
        };
        Text.Row(vec![
            Span(&Guest.Name, Role::Strong),
            Dim(format!(
                "  {}  ",
                Locale.T(M::SandboxPrincipal {
                    Name: &Guest.PrincipalId
                })
            )),
            Span(Locale.T(State), Role),
        ]);
    }
    if List.Items.is_empty() {
        Text.Row(vec![Dim(Locale.T(M::ListEmpty))]);
    }
    Output::Show(&Text);
    Ok(())
}

async fn ShowDevices(Client: &Client, Locale: &Locale, JsonMode: bool) -> Result<()> {
    let List = Device::ListDevices(Client).await?;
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
            let Processors = Capabilities.Processors.clone().unwrap_or_default();
            for (Cpu, Count) in Grouped(&Processors, |Cpu| {
                format!("{}\t{:?}\t{:?}", Cpu.Model, Cpu.Cores, Cpu.Threads)
            }) {
                let Amount = match (Cpu.Cores, Cpu.Threads) {
                    (Some(Cores), Some(Threads)) => Locale.T(M::DeviceSpecCoresThreads {
                        Cores: &(Cores * Count).to_string(),
                        Threads: &(Threads * Count).to_string(),
                    }),
                    _ => Capabilities
                        .Cpus
                        .map(|Cpus| Locale.T(M::DeviceSpecThreads { Count: Cpus }))
                        .unwrap_or_default(),
                };
                Specs.push((Counted(&HardwareName(&Cpu.Model), Count), Amount));
            }
            if Processors.is_empty()
                && let Some(Cpus) = Capabilities.Cpus
            {
                Specs.push((
                    Locale.T(M::DeviceSpecCpu),
                    Locale.T(M::DeviceSpecThreads { Count: Cpus }),
                ));
            }
            if let Some(Memory) = Capabilities.MemoryBytes {
                Specs.push((
                    Capabilities
                        .Memory
                        .as_ref()
                        .and_then(MemoryName)
                        .unwrap_or_else(|| Locale.T(M::DeviceSpecMemory)),
                    Gibibytes(Memory),
                ));
            }
            for (Gpu, Count) in Grouped(&Capabilities.Gpus, |Gpu| {
                format!("{}\t{:?}", Gpu.Model, Gpu.MemoryBytes)
            }) {
                Specs.push((
                    Counted(&HardwareName(&Gpu.Model), Count),
                    Gpu.MemoryBytes.map(Gibibytes).unwrap_or_default(),
                ));
            }
            let Disks = Capabilities.Disks.clone().unwrap_or_default();
            for (Disk, Count) in Grouped(&Disks, |Disk| {
                format!("{}\t{:?}\t{:?}", Disk.Model, Disk.Bytes, Disk.Kind)
            }) {
                let Kind = match Disk.Kind {
                    Some(DeviceDiskKind::Nvme) => "  NVMe",
                    Some(DeviceDiskKind::Ssd) => "  SSD",
                    Some(DeviceDiskKind::Hdd) => "  HDD",
                    Some(DeviceDiskKind::Usb) => "  USB",
                    None => "",
                };
                Specs.push((
                    format!("{}{Kind}", Counted(&Disk.Model, Count)),
                    Disk.Bytes.map(DiskSize).unwrap_or_default(),
                ));
            }
            for Adapter in Capabilities.Adapters.iter().flatten() {
                let Address = Adapter
                    .Addresses
                    .iter()
                    .find(|Address| !Address.contains(':'))
                    .or(Adapter.Addresses.first())
                    .map(|Address| format!("  {Address}"))
                    .unwrap_or_default();
                Specs.push((
                    format!(
                        "{}{Address}",
                        Adapter.Model.as_deref().unwrap_or(&Adapter.Name)
                    ),
                    Adapter.SpeedMbps.map(LinkSpeed).unwrap_or_default(),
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

async fn ShowTransfers(Client: &Client, Locale: &Locale, JsonMode: bool) -> Result<()> {
    let List = Device::ListTransfers(Client).await?;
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
            (TransferMode::Direct, Some(Endpoint)) => Locale.T(M::TransferDirect { Endpoint }),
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

async fn ShowConnections(Client: &Client, Locale: &Locale, JsonMode: bool) -> Result<()> {
    let Report = Device::Connections(Client).await?;
    if JsonMode {
        Output::Line(json!(Report));
        return Ok(());
    }
    Output::Line(format!(
        "{}  {}",
        Locale.T(M::DevicePairHost),
        Report.HostId
    ));
    match Report.Bind {
        Some(Bind) => Output::Line(Locale.T(M::DeviceListener { Address: &Bind })),
        None => Output::Line(Locale.T(M::DevicePairDisabled)),
    }
    if Report.Items.is_empty() {
        Output::Line(Locale.T(M::DeviceNoLinks));
    }
    for Link in Report.Items {
        let Carrier = match Link.Carrier {
            ArmillaryProtocol::DeviceCarrier::Tcp => "TCP",
            ArmillaryProtocol::DeviceCarrier::WebSocket => "WebSocket",
        };
        Output::Line(Locale.T(M::DeviceObserved {
            Device: &Link.DeviceId,
            Carrier,
            Tls: &Link.TlsVersion,
            Group: &Link.KeyExchange,
        }));
    }
    Ok(())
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
/// A disk's size in decimal units, as disks are sold: 500 GB, 1.92 TB.
fn DiskSize(Bytes: u64) -> String {
    if Bytes >= 1_000_000_000_000 {
        let Text = format!("{:.2}", Bytes as f64 / 1e12);
        format!("{} TB", Text.trim_end_matches('0').trim_end_matches('.'))
    } else {
        format!("{:.0} GB", Bytes as f64 / 1e9)
    }
}
/// A link speed: 100 Mb/s, 1 Gb/s, 2.5 Gb/s.
fn LinkSpeed(Mbps: u64) -> String {
    if Mbps >= 1000 {
        let Text = format!("{:.1}", Mbps as f64 / 1000.0);
        format!("{} Gb/s", Text.trim_end_matches('0').trim_end_matches('.'))
    } else {
        format!("{Mbps} Mb/s")
    }
}
/// A processor or GPU model without trademark signs, clock and the maker's series prefixes.
fn HardwareName(Model: &str) -> String {
    let Model = Model.split('@').next().unwrap_or(Model);
    let Model = ["(R)", "(r)", "(TM)", "(tm)", "(C)"]
        .iter()
        .fold(Model.to_owned(), |Model, Sign| Model.replace(Sign, ""));
    let Model = Model
        .trim()
        .trim_start_matches("NVIDIA ")
        .trim_start_matches("GeForce ");
    Model
        .split_whitespace()
        .filter(|Word| *Word != "CPU")
        .collect::<Vec<_>>()
        .join(" ")
}
/// The generation and module type of memory, such as `DDR5 RDIMM`.
fn MemoryName(Memory: &DeviceMemory) -> Option<String> {
    let Module = Memory.Module.as_ref().map(|Module| match Module {
        DeviceMemoryModule::Rdimm => "RDIMM",
        DeviceMemoryModule::Lrdimm => "LRDIMM",
        DeviceMemoryModule::Udimm => "UDIMM",
        DeviceMemoryModule::SoDimm => "SO-DIMM",
    });
    let Name = [Memory.Kind.as_deref(), Module]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    (!Name.is_empty()).then_some(Name)
}
/// A name with how many there are in front when more than one.
fn Counted(Name: &str, Count: u64) -> String {
    if Count > 1 {
        format!("{Count} × {Name}")
    } else {
        Name.to_owned()
    }
}
/// Items that are the same, each with how many there are, in the order they first appear.
fn Grouped<'Items, Item>(
    Items: &'Items [Item],
    Key: impl Fn(&Item) -> String,
) -> Vec<(&'Items Item, u64)> {
    let mut Groups: Vec<(String, &Item, u64)> = vec![];
    for Item in Items {
        let Named = Key(Item);
        match Groups.iter_mut().find(|(Each, _, _)| *Each == Named) {
            Some((_, _, Count)) => *Count += 1,
            None => Groups.push((Named, Item, 1)),
        }
    }
    Groups
        .into_iter()
        .map(|(_, Item, Count)| (Item, Count))
        .collect()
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
    let Program = super::Update::Program()
        .ok_or_else(|| Failure::New("Device.Background", "The place of the program is unknown"))?;
    ArmillaryClientCore::Platform::Background::Start(Program, Server, KeyFile)
}
use ArmillaryClientCore::Platform::Background::Startup;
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

async fn Sandbox(
    Client: &Client,
    Arguments: &ArgMatches,
    Locale: &Locale,
    JsonMode: bool,
) -> Result<()> {
    use crate::Registry::{Feature, Operation as Op, PathValue::Identifier};
    use ArmillaryProtocol::{SandboxAction as A, SandboxControls, ValidateDocument};
    let Invalid = || Failure::New("Request.Invalid", Locale.T(M::SandboxInvalid));
    if !Feature::SandboxControl.ProvidedBy(&Client.Discover().await?) {
        return Err(Failure::Unsupported(
            "Sandbox.Unsupported",
            Locale.T(M::SandboxUnsupported),
        ));
    }
    let Read = |Name: &str| Arguments.get_one::<String>(Name).map(String::as_str);
    let Action = Read("Action").ok_or_else(Invalid)?.to_ascii_lowercase();
    let Value = Client
        .Json(&Op::ListSandboxControls.Endpoint(&[])?, None, None, None)
        .await?;
    ValidateDocument("SandboxControls", &Value)
        .map_err(|Why| Failure::New("Protocol.Invalid", Why))?;
    let mut List: SandboxControls = serde_json::from_value(Value).map_err(|_| Invalid())?;
    if Action != "list" {
        let Id = Read("Sandbox").ok_or_else(Invalid)?;
        let Generation = Read("Generation")
            .ok_or_else(Invalid)?
            .parse::<u64>()
            .map_err(|_| Invalid())?;
        let Item = List
            .Items
            .iter_mut()
            .find(|Item| Item.Id == Id && Item.Generation == Generation)
            .ok_or_else(Invalid)?;
        let Operation = Read("Operation");
        let (Route, Body) = match Action.as_str() {
            "approve" | "cancel" => {
                let Pending = Item
                    .Pending
                    .as_ref()
                    .filter(|P| Some(P.Id.as_str()) == Operation)
                    .ok_or_else(Invalid)?;
                (
                    if Action == "approve" {
                        Op::ApproveSandboxOperation
                    } else {
                        Op::CancelSandboxOperation
                    },
                    json!(Pending),
                )
            }
            "reconcile" if Operation.is_none() => {
                (Op::ReconcileSandbox, json!({"Generation":Generation}))
            }
            _ if Operation.is_none() => {
                let Kind = match Action.as_str() {
                    "create" => A::Create,
                    "start" => A::Start,
                    "stop" => A::Stop,
                    "reset" => A::Reset,
                    "destroy" => A::Destroy,
                    _ => return Err(Invalid()),
                };
                if !Item.Actions.contains(&Kind) {
                    return Err(Invalid());
                }
                (
                    Op::RequestSandboxOperation,
                    json!({"Generation":Generation,"Action":Kind}),
                )
            }
            _ => return Err(Invalid()),
        };
        let Response = Client
            .Json(
                &Route.Endpoint(&[("SandboxId", Identifier(Id))])?,
                Some(Body),
                None,
                None,
            )
            .await?;
        if Route == Op::RequestSandboxOperation {
            ValidateDocument("SandboxOperation", &Response)
                .map_err(|Why| Failure::New("Protocol.Invalid", Why))?;
            Item.Pending = Some(serde_json::from_value(Response).map_err(|_| Invalid())?);
            Item.Actions.clear();
        } else {
            ValidateDocument("SandboxControl", &Response)
                .map_err(|Why| Failure::New("Protocol.Invalid", Why))?;
            *Item = serde_json::from_value(Response).map_err(|_| Invalid())?;
        }
        List.Items.retain(|Item| Item.Id == Id);
    } else if ["Generation", "Operation", "Sandbox"]
        .iter()
        .any(|Key| Read(Key).is_some())
    {
        return Err(Invalid());
    }
    if JsonMode {
        Output::Line(json!(List));
    } else {
        let mut Text = Text::default();
        Text.Row(vec![Span(Locale.T(M::SandboxControls), Role::Strong)]);
        for Item in &List.Items {
            ShowSandbox(Item, Locale, &mut Text);
        }
        if List.Items.is_empty() {
            Text.Row(vec![Dim(Locale.T(M::ListEmpty))]);
        }
        Output::Show(&Text);
    }
    Ok(())
}

fn ShowSandbox(Item: &ArmillaryProtocol::SandboxControl, Locale: &Locale, Text: &mut Text) {
    use ArmillaryProtocol::{
        SandboxAction as A, SandboxMode, SandboxOperationState as O, SandboxState as S,
    };
    let State = match Item.State {
        S::Reserved => M::SandboxReserved,
        S::Starting => M::SandboxStarting,
        S::Stopped => M::SandboxStopped,
        S::Ready => M::SandboxReady,
        S::Reconciling => M::SandboxReconciling,
        S::Destroyed => M::SandboxDestroyed,
        S::Draining => M::SandboxDraining,
    };
    let Mode = if Item.Mode == SandboxMode::Resident {
        M::SandboxResident
    } else {
        M::SandboxExclusive
    };
    let Link = if Item.Online {
        M::SandboxOnline
    } else {
        M::SandboxOffline
    };
    let ProbeLabel = if Item.ProbeAllowed {
        M::SandboxProbe
    } else {
        M::SandboxNoProbe
    };
    Text.Row(vec![
        Span(&Item.Id, Role::Strong),
        Plain(format!(
            "  {} · {} · {}",
            Locale.T(M::SandboxGeneration {
                Number: &Item.Generation.to_string()
            }),
            Locale.T(Mode),
            Locale.T(State)
        )),
    ]);
    Text.Row(vec![Dim(format!(
        "  {} · {}",
        Locale.T(Link),
        Locale.T(ProbeLabel)
    ))]);
    if Item.State == S::Stopped && Item.Mode == SandboxMode::Exclusive {
        Text.Row(vec![Dim(Locale.T(M::SandboxRetained))]);
    }
    if let Some(Op) = &Item.Pending {
        let Name = match Op.Action {
            A::Create => M::SandboxCreate,
            A::Start => M::SandboxStart,
            A::Stop => M::SandboxStop,
            A::Reset => M::SandboxReset,
            A::Destroy => M::SandboxDestroy,
        };
        let Waiting = if Op.State == O::Pending {
            M::SandboxPending
        } else if Op.State == O::Approved {
            M::SandboxApproved
        } else {
            M::SandboxUnknown
        };
        Text.Row(vec![Span(
            format!("  {} · {} · {}", Locale.T(Name), Locale.T(Waiting), Op.Id),
            Role::Warn,
        )]);
        if matches!(Op.Action, A::Reset | A::Destroy) {
            Text.Row(vec![Span(Locale.T(M::SandboxErase), Role::Warn)]);
            if let Some(Saved) = &Item.Saved {
                Text.Row(vec![Dim(Locale.T(M::SandboxSaved {
                    Artifact: &Saved.ArtifactId,
                }))]);
            } else if Item.Discard {
                Text.Row(vec![Dim(Locale.T(M::SandboxDiscard))]);
            }
        } else if Op.Action == A::Stop {
            Text.Row(vec![Dim(Locale.T(M::SandboxRetain))]);
        }
    }
}
