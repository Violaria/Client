pub(crate) mod Arguments;
mod Client;
pub(crate) use Client::ReleaseNotes;
pub(crate) mod Commands;
mod Completion;
pub(crate) mod Configuration;
mod Device;
mod Dispatch;
mod Help;
mod Identity;
mod Shell;
pub use ArmillaryClient::Observation;
pub(crate) mod Observe;
mod Remote;
pub(crate) mod Spelling;
mod Stage;
pub(crate) mod State;
pub use ArmillaryClient::Submission;
#[cfg(test)]
mod SubmissionTests;
mod Update;
use crate::{
    Locale,
    Messages::Message as M,
    Ports::{ClientPort, Command as AppCommand, SessionCommand},
    Present::{Detail, Dim, Plain, Role, Span, Text},
    Transport::{Failure, Result},
};
use Arguments::*;
use Commands::{ClientOperation, Operation, SessionOperation, StageOperation};
pub(crate) use Dispatch::Desk;
pub(crate) use Dispatch::ResolveSession;
use Dispatch::{ExecuteCommand, Invoked};
use State::*;
pub(crate) use Update::Watch as Updates;
use clap::ArgMatches;
use serde_json::json;
use std::path::PathBuf;
pub async fn Run() {
    Update::Remember();
    let Args = Help::Written(std::env::args().collect());
    let mut Settings = match LoadSettings() {
        Ok(Settings) => Settings,
        Err(Error) => {
            let Locale = Locale::New(&SelectedLanguage(&Args, &Settings::default()));
            if JsonRequested(&Args) {
                crate::Output::Line(FaultDocument(&Error));
            } else {
                PresentFault(&Locale, &Error, "");
            }
            std::process::exit(FaultExit);
        }
    };
    let Language = SelectedLanguage(&Args, &Settings);
    let Locale = Locale::New(&Language);
    let Arguments = Args.clone();
    if Help::Requested(&Arguments) {
        crate::Output::Show(&Help::Of(&Locale, &Arguments));
        return;
    }
    let Matches = match Cli(&Locale).try_get_matches_from(Args) {
        Ok(Matches) => Matches,
        Err(Error) => {
            let Fault = UsageFault(&Error);
            if JsonRequested(&Arguments) {
                crate::Output::Line(FaultDocument(&Fault));
            } else {
                let mut Text = FaultText(&Locale, &Fault, "");
                Text.Blank();
                Text.Row(vec![
                    Dim(Locale.T(M::Usage)),
                    Plain("  "),
                    Plain(Help::ReachedUsage(&Locale, &Arguments)),
                ]);
                Text.Row(vec![Dim(Locale.T(M::HelpMore {
                    Command: &Help::HelpCommand(&Arguments).replace(" --help", ""),
                }))]);
                crate::Output::ShowNotice(&Text);
            }
            std::process::exit(UsageExit);
        }
    };
    if Matches.get_flag("Version") {
        crate::Output::Line(format_args!("Armillary CLI {}", env!("CARGO_PKG_VERSION")));
        return;
    }
    let Matches = if Matches.subcommand().is_some() {
        Matches
    } else {
        // Without a command a person at a terminal gets the interactive terminal; a pipe gets the help.
        let Opened = AtTerminal()
            .then(|| {
                let Line = Arguments.iter().map(String::as_str);
                Cli(&Locale).try_get_matches_from(Line.chain(["Session", "Open"]))
            })
            .and_then(|Parsed| Parsed.ok());
        match Opened {
            Some(Opened) if !Opened.get_flag("Json") => Opened,
            _ => {
                crate::Output::Show(&Help::Root(&Locale));
                return;
            }
        }
    };
    if let Some(Server) = &Settings.Server {
        // Set once, before anything asks for the server.
        SignedIn.set(Server.clone()).ok();
    }
    // The environment window comes before the launch flag; neither is saved.
    if let Err(Error) = CompactionPin(&Matches, &Locale) {
        PresentFault(&Locale, &Error, &DefaultServer());
        std::process::exit(FaultExit);
    }
    crate::ApprovalMode::SetAnonymous(Matches.get_flag("Anonymous"));
    crate::ApprovalMode::Set(
        if Matches.get_flag("ApproveAll") {
            Some(ArmillaryProtocol::ApprovalMode::ApproveAll)
        } else {
            Matches
                .get_flag("Auto")
                .then_some(ArmillaryProtocol::ApprovalMode::Auto)
        },
        Settings.ApprovalMode.clone(),
    );
    // The server is the one the command names, else the default one.
    let ServerDefault = DefaultServer();
    let Server = Matches
        .get_one::<String>("Server")
        .map(String::as_str)
        .unwrap_or(&ServerDefault);
    if let Err(Error) = Execute(&Matches, &Locale, &mut Settings, Server).await {
        if let Ok((Command, ..)) = Invoked(&Matches) {
            let Name = format!(
                "{} {}",
                Spelling::Shown(Command.Noun),
                Spelling::Shown(Command.Verb)
            );
            // The failure itself is shown below; one that cannot be kept is only shown.
            Client::Record(&Name, &Error).ok();
        }
        if Matches.get_flag("Json") {
            crate::Output::Line(FaultDocument(&Error));
        } else {
            PresentFault(&Locale, &Error, Server);
        }
        std::process::exit(FaultExit);
    }
}
/// Whether a person is at both ends: input and output are terminals.
fn AtTerminal() -> bool {
    use std::io::IsTerminal;
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}
/// Exit status of a command that failed.
const FaultExit: i32 = 1;
/// Exit status of a command line that could not be parsed.
const UsageExit: i32 = 2;
/// The JSON document a `--json` command prints for a fault.
fn FaultDocument(Error: &Failure) -> serde_json::Value {
    json!({"Error":{"Code":Error.Code,"Class":Error.Class,"Message":Error.Details,"Params":Error.Params}})
}
/// A fault as it is shown: its text, then its code and diagnostic message,
/// then its parameters, one per row. The parameters carry the reason when
/// there is one.
fn FaultText(Locale: &Locale, Error: &Failure, Server: &str) -> Text {
    let mut Text = Text::default();
    Text.Row(vec![
        Span("✗ ", Role::Bad),
        Span(Locale.Error(Error, Server), Role::Strong),
    ]);
    Text.Row(vec![
        Plain("  "),
        Dim(&Error.Code),
        Dim(" · "),
        Plain(&Error.Details),
    ]);
    if let Some(Params) = Error.Params.as_object() {
        let mut Detail = Detail::default();
        for (Name, Value) in Params {
            let Shown = match Value {
                serde_json::Value::String(Text) => Text.clone(),
                serde_json::Value::Array(Items) => Items
                    .iter()
                    .map(|Item| match Item {
                        serde_json::Value::String(Text) => Text.clone(),
                        Other => Other.to_string(),
                    })
                    .collect::<Vec<_>>()
                    .join(", "),
                Other => Other.to_string(),
            };
            Detail.Text(format!("  {Name}"), Shown);
        }
        Text.Rows(Detail.Rows());
    }
    Text
}
/// Writes a fault to the error stream.
fn PresentFault(Locale: &Locale, Error: &Failure, Server: &str) {
    crate::Output::ShowNotice(&FaultText(Locale, Error, Server));
}
/// The Host a command or the terminal interface addresses: the local Host
/// with its configuration, or the remote one with its address.
pub(crate) fn HostLabel(Locale: &Locale, Local: Option<&str>, Server: &str) -> String {
    match Local {
        Some(Config) => {
            // The file name identifies the configuration; its directory is the caller's.
            // A path that ends in no file name is shown as given.
            let Name = match std::path::Path::new(Config).file_name() {
                Some(Name) => Name.to_string_lossy().into_owned(),
                None => Config.to_owned(),
            };
            Locale.T(M::HostLocal { Config: &Name })
        }
        None => Locale.T(M::HostRemote { Server }),
    }
}
/// Names the Host a command addresses, in one row on the error stream.
fn HostLine(Locale: &Locale, Local: Option<&str>, Server: &str) -> Text {
    let mut Text = Text::default();
    Text.Row(vec![Dim(HostLabel(Locale, Local, Server))]);
    Text
}
async fn Execute(
    Matches: &ArgMatches,
    Locale: &Locale,
    Settings: &mut Settings,
    Server: &str,
) -> Result<()> {
    if let Some(Language) = Matches.get_one::<String>("Lang")
        && !crate::Registry::Languages.contains(&Language.as_str())
    {
        return Err(Failure::New(
            "Argument.Language",
            format!(
                "Supported language codes: {}",
                crate::Registry::Languages.join(", ")
            ),
        ));
    }
    let (Command, _, Arguments) = Invoked(Matches)?;
    let Operation = Command.Operation;
    let Terminal = Operation == Operation::Session(SessionOperation::TerminalOpen);
    if Terminal {
        crate::Terminal::CheckTerminal(Matches.get_flag("Json"))?;
    }
    if Operation == Operation::LanguageSet {
        let Language = Value(Arguments, "Language")?;
        UpdateSettings(Settings, |Fresh| Fresh.Language = Some(Language.into()))?;
        crate::Output::Line(Locale::New(Language).T(M::LanguageSaved));
        return Ok(());
    }
    if Operation == Operation::LocationSet {
        // The argument parser accepted both as degrees within their limits.
        let Degrees = |Name: &str| -> Result<f64> {
            Value(Arguments, Name)?.parse().map_err(|_| {
                Failure::New(
                    "Argument.Degrees",
                    format!("{Name} is not a number of degrees"),
                )
            })
        };
        let Location = crate::Sky::Location {
            Latitude: Degrees("Latitude")?,
            Longitude: Degrees("Longitude")?,
        };
        UpdateSettings(Settings, |Fresh| Fresh.Location = Some(Location))?;
        crate::Output::Line(Locale.T(M::LocationSaved));
        return Ok(());
    }
    if let Operation::Identity(Operation) = Operation {
        let JsonMode = Matches.get_flag("Json");
        return Identity::Execute(Operation, Arguments, Locale, Settings, JsonMode).await;
    }
    if Operation == Operation::ProjectServe {
        return Dispatch::ProjectServe::Run(Arguments.get_flag("Changes")).await;
    }
    if let Operation::Plugin(Operation) = Operation {
        return Dispatch::ProjectPlugins::Execute(
            Operation,
            Arguments,
            Locale,
            Matches.get_flag("Json"),
        )
        .await;
    }
    if let Operation::Task(Operation) = Operation {
        return Dispatch::ProjectTasks::Execute(
            Operation,
            Arguments,
            Locale,
            Matches.get_flag("Json"),
        );
    }
    // The pictures of the elements are this client's own; the other stage
    // commands work on the settings, which the Host keeps.
    if Operation == Operation::Stage(StageOperation::Show) {
        Stage::ShowNamed(Arguments, Locale);
        return Ok(());
    }
    // The key file is the one the command names, else the one the
    // environment names, else this client's.
    let KeyFile = match Matches
        .get_one::<String>("KeyFile")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("ARMILLARY_KEY_FILE").map(PathBuf::from))
    {
        Some(Named) => Named,
        None => KeyPath()?,
    };
    if Operation == Operation::Client(ClientOperation::Update)
        && let Some(Automatic) = Arguments.get_one::<String>("Automatic")
    {
        let On = Automatic == "On";
        UpdateSettings(Settings, |Fresh| Fresh.AutomaticUpdate = Some(On))?;
        crate::Output::Line(Locale.T(if On {
            M::UpdateAutomaticOn
        } else {
            M::UpdateAutomaticOff
        }));
        return Ok(());
    }
    if let Operation::Client(Operation) = Operation {
        let JsonMode = Matches.get_flag("Json");
        return Client::Execute(Operation, Arguments, Locale, Server, &KeyFile, JsonMode).await;
    }
    if let Operation::Device(Operation) = Operation {
        let JsonMode = Matches.get_flag("Json");
        return Device::Execute(
            Operation, Arguments, Locale, Server, &KeyFile, Settings, JsonMode,
        )
        .await;
    }
    if Operation == Operation::ProjectSsh {
        let Opening = Remote::Opening {
            Host: Value(Arguments, "Host")?,
            Directory: Value(Arguments, "Directory")?,
        };
        return Remote::Open(Opening, Locale, Server, &KeyFile).await;
    }
    if Operation == Operation::AuthLogin {
        Login(Arguments, Locale, Server, &KeyFile).await?;
        // The stored key belongs to this server, so later commands go there.
        if KeyFile == KeyPath()? {
            UpdateSettings(Settings, |Fresh| Fresh.Server = Some(Server.into()))?;
        }
        return Ok(());
    }
    if Operation == Operation::AuthLogout {
        RemoveKey(&KeyFile)?;
        if KeyFile == KeyPath()? && Settings.Server.is_some() {
            UpdateSettings(Settings, |Fresh| Fresh.Server = None)?;
        }
        crate::Output::Line(Locale.T(M::AuthLoggedOut));
        return Ok(());
    }
    if Matches.get_one::<String>("Local").is_some()
        && [
            SessionOperation::RunStart,
            SessionOperation::RunRetry,
            SessionOperation::WorkflowStart,
            SessionOperation::Compact,
        ]
        .map(Operation::Session)
        .contains(&Operation)
        && Arguments.get_flag("Detach")
    {
        return Err(Failure::New(
            "Argument.LocalDetach",
            "Local foreground execution cannot detach; use a server Host",
        ));
    }
    let Client = if let Some(Config) = Matches.get_one::<String>("Local") {
        ClientPort::Local(std::path::Path::new(Config)).await?
    } else {
        ClientPort::ConnectRemote(Server, &KeyFile).await?
    };
    let Result = async {
        let Meta = Client.Discover().await?;
        let Scope = if Client.IsLocal() { format!("local:{}",Meta.ServerInstanceId) }
                    else { format!("remote:{Server}:{}",Meta.ServerInstanceId) };
        // The old global selection belongs only to the original default service.
        if !Client.IsLocal() && Server == FallbackServer
            && !Settings.SelectedSessions.contains_key(&Scope)
            && let Some(Previous) = Settings.SessionId.clone()
            && Client.Request(AppCommand::Session(SessionCommand::Snapshot(Previous.clone()))).await.is_ok()
        {
            UpdateSettings(Settings, |Fresh| { Fresh.SelectedSessions.entry(Scope.clone()).or_insert(Previous); })?;
        }
        if !Matches.get_flag("Json") && !Terminal {
            crate::Output::ShowNotice(&HostLine(
                Locale,
                Matches.get_one::<String>("Local").map(String::as_str),
                Server,
            ));
        }
        // Idempotency keys belong to a principal, so a pending submission is
        // retried by any key of the principal that made it.
        let SubmissionScope=if Client.IsLocal(){format!("local:{}",Meta.ServerInstanceId)}
            else{format!("remote:{}:{}",Meta.ServerInstanceId,PrincipalOf(&Client).await?)};
        tokio::select! {
            Result=ExecuteCommand(Matches,Locale,Settings,&Client,&Scope,&SubmissionScope)=>Result,
            _=Interrupted()=>{
                if !Matches.get_flag("Json") {crate::Output::Notice(Locale.T(if Client.IsLocal(){M::LocalStopped}else{M::Disconnected}));}
                Ok(())
            }
        }
    }.await;
    Client.Shutdown().await;
    Result
}
/// The principal a remote client's key belongs to.
async fn PrincipalOf(Client: &ClientPort) -> Result<String> {
    let Identity = Client
        .Request(AppCommand::ClientApi(Box::new(
            crate::Ports::ClientApiCommand::Identity,
        )))
        .await?;
    Ok(crate::Wire::Text(&Identity["Principal"], "Id")?.to_owned())
}
/// Reads a key, keeps it once the server accepts it, and names its principal.
async fn Login(
    Arguments: &ArgMatches,
    Locale: &Locale,
    Server: &str,
    KeyFile: &std::path::Path,
) -> Result<()> {
    let Key = crate::Gateway::ReadSecret(
        Arguments.get_one::<String>("File").map(String::as_str),
        Arguments.get_flag("Stdin"),
        Locale,
    )?;
    let Client = ClientPort::Remote(crate::Transport::Client::WithKey(Server, &Key)?);
    let Identity = Client
        .Request(AppCommand::ClientApi(Box::new(
            crate::Ports::ClientApiCommand::Identity,
        )))
        .await?;
    StoreKey(KeyFile, &Key)?;
    crate::Output::Line(Locale.T(M::AuthLoggedIn {
        Principal: crate::Wire::Text(&Identity["Principal"], "Id")?,
        File: &KeyFile.display().to_string(),
    }));
    Ok(())
}
/// The server addressed when neither `--server` nor `--local` is given: the
/// one the environment names, else the one signed in to, else this machine.
pub(crate) fn DefaultServer() -> String {
    match std::env::var("ARMILLARIUM_URL") {
        Ok(Server) => Server,
        Err(_) => match SignedIn.get() {
            Some(Server) => Server.clone(),
            None => FallbackServer.into(),
        },
    }
}
static SignedIn: std::sync::OnceLock<String> = std::sync::OnceLock::new();
const FallbackServer: &str = "http://127.0.0.1:8642";
/// Completes when the process is asked to stop, by Ctrl+C too when `keyboard` is set.
async fn Interrupted() {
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
/// Sets the window that goes with every Run and input of this process.
fn CompactionPin(Matches: &clap::ArgMatches, Locale: &Locale) -> Result<()> {
    use crate::CompactionWindow as window;
    let Environment = std::env::var(window::Environment)
        .ok()
        .filter(|Text| !Text.trim().is_empty());
    let Pin = if let Some(Text) = Environment {
        let Some((Tokens, Raised)) = window::FromEnvironment(&Text) else {
            return Err(Failure::New(
                "Argument.CompactionWindow",
                Locale.T(M::AutocompactInvalid { Value: &Text }),
            ));
        };
        if Raised {
            eprintln!("{}", Locale.T(M::AutocompactRaised { Value: &Text }));
        }
        Some(ArmillaryProtocol::CompactionWindowOverride {
            Tokens,
            Source: "Environment".into(),
        })
    } else if let Some(Text) = Matches.get_one::<String>("AutoCompact") {
        let Tokens = window::FromCommand(Text).ok_or_else(|| {
            Failure::New(
                "Argument.CompactionWindow",
                Locale.T(M::AutocompactInvalid { Value: Text }),
            )
        })?;
        Some(ArmillaryProtocol::CompactionWindowOverride {
            Tokens,
            Source: "Launch".into(),
        })
    } else {
        None
    };
    window::SetPin(Pin);
    Ok(())
}
