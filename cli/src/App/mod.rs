pub(crate) mod Arguments;
mod Client;
pub(crate) use Client::RELEASE_NOTES;
pub(crate) mod Commands;
mod Completion;
mod Computer;
pub(crate) mod Configuration;
mod Dispatch;
mod Help;
mod Identity;
pub use ArmillaryClient::Observation;
pub(crate) mod Observe;
mod Remote;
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
    Present::{Detail, Role, Text, dim, plain, span},
    Transport::{Failure, Result},
};
use Arguments::*;
use clap::ArgMatches;
use Commands::{ClientOperation, Operation, SessionOperation, StageOperation};
pub(crate) use Dispatch::Desk;
pub(crate) use Dispatch::resolveSession;
use Dispatch::{executeCommand, invoked};
use serde_json::json;
use State::*;
use std::path::PathBuf;
pub(crate) use Update::Watch as Updates;
pub async fn run() {
    Update::remember();
    let args = Help::written(std::env::args().collect());
    let mut settings = match loadSettings() {
        Ok(settings) => settings,
        Err(error) => {
            let locale = Locale::new(&selectedLanguage(&args, &Settings::default()));
            if jsonRequested(&args) {
                crate::Output::line(faultDocument(&error));
            } else {
                presentFault(&locale, &error, "");
            }
            std::process::exit(FAULT_EXIT);
        }
    };
    let language = selectedLanguage(&args, &settings);
    let locale = Locale::new(&language);
    let arguments = args.clone();
    if Help::requested(&arguments) {
        crate::Output::show(&Help::of(&locale, &arguments));
        return;
    }
    let matches = match cli(&locale).try_get_matches_from(args) {
        Ok(matches) => matches,
        Err(error) => {
            let fault = usageFault(&error);
            if jsonRequested(&arguments) {
                crate::Output::line(faultDocument(&fault));
            } else {
                let mut text = faultText(&locale, &fault, "");
                text.blank();
                text.row(vec![
                    dim(locale.t(M::Usage)),
                    plain("  "),
                    plain(Help::reachedUsage(&locale, &arguments)),
                ]);
                text.row(vec![dim(locale.t(M::HelpMore {
                    command: &Help::helpCommand(&arguments).replace(" --help", ""),
                }))]);
                crate::Output::showNotice(&text);
            }
            std::process::exit(USAGE_EXIT);
        }
    };
    if matches.get_flag("version") {
        crate::Output::line(format_args!("Armillary CLI {}", env!("CARGO_PKG_VERSION")));
        return;
    }
    let matches = if matches.subcommand().is_some() {
        matches
    } else {
        // Without a command a person at a terminal gets the interactive terminal; a pipe gets the help.
        let opened = atTerminal()
            .then(|| {
                let line = arguments.iter().map(String::as_str);
                cli(&locale).try_get_matches_from(line.chain(["session", "open"]))
            })
            .and_then(|parsed| parsed.ok());
        match opened {
            Some(opened) if !opened.get_flag("json") => opened,
            _ => {
                crate::Output::show(&Help::root(&locale));
                return;
            }
        }
    };
    if let Some(server) = &settings.Server {
        // Set once, before anything asks for the server.
        SIGNED_IN.set(server.clone()).ok();
    }
    // The environment window comes before the launch flag; neither is saved.
    if let Err(error) = compactionPin(&matches, &locale) {
        presentFault(&locale, &error, &defaultServer());
        std::process::exit(FAULT_EXIT);
    }
    crate::ApprovalMode::setAnonymous(matches.get_flag("anonymous"));
    crate::ApprovalMode::set(
        if matches.get_flag("approveAll") {
            Some(ArmillaryProtocol::ApprovalMode::ApproveAll)
        } else {
            matches
                .get_flag("auto")
                .then_some(ArmillaryProtocol::ApprovalMode::Auto)
        },
        settings.ApprovalMode.clone(),
    );
    // The server is the one the command names, else the default one.
    let serverDefault = defaultServer();
    let server = matches
        .get_one::<String>("server")
        .map(String::as_str)
        .unwrap_or(&serverDefault);
    if let Err(error) = execute(&matches, &locale, &mut settings, server).await {
        if let Ok((command, ..)) = invoked(&matches) {
            let name = format!("{} {}", command.noun, command.verb);
            // The failure itself is shown below; one that cannot be kept is only shown.
            Client::record(&name, &error).ok();
        }
        if matches.get_flag("json") {
            crate::Output::line(faultDocument(&error));
        } else {
            presentFault(&locale, &error, server);
        }
        std::process::exit(FAULT_EXIT);
    }
}
/// Whether a person is at both ends: input and output are terminals.
fn atTerminal() -> bool {
    use std::io::IsTerminal;
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}
/// Exit status of a command that failed.
const FAULT_EXIT: i32 = 1;
/// Exit status of a command line that could not be parsed.
const USAGE_EXIT: i32 = 2;
/// The JSON document a `--json` command prints for a fault.
fn faultDocument(error: &Failure) -> serde_json::Value {
    json!({"error":{"code":error.code,"class":error.class,"message":error.details,"params":error.params}})
}
/// A fault as it is shown: its text, then its code and diagnostic message,
/// then its parameters, one per row. The parameters carry the reason when
/// there is one.
fn faultText(locale: &Locale, error: &Failure, server: &str) -> Text {
    let mut text = Text::default();
    text.row(vec![
        span("✗ ", Role::Bad),
        span(locale.error(error, server), Role::Strong),
    ]);
    text.row(vec![
        plain("  "),
        dim(&error.code),
        dim(" · "),
        plain(&error.details),
    ]);
    if let Some(params) = error.params.as_object() {
        let mut detail = Detail::default();
        for (name, value) in params {
            let shown = match value {
                serde_json::Value::String(text) => text.clone(),
                serde_json::Value::Array(items) => items
                    .iter()
                    .map(|item| match item {
                        serde_json::Value::String(text) => text.clone(),
                        other => other.to_string(),
                    })
                    .collect::<Vec<_>>()
                    .join(", "),
                other => other.to_string(),
            };
            detail.text(format!("  {name}"), shown);
        }
        text.rows(detail.rows());
    }
    text
}
/// Writes a fault to the error stream.
fn presentFault(locale: &Locale, error: &Failure, server: &str) {
    crate::Output::showNotice(&faultText(locale, error, server));
}
/// The Host a command or the terminal interface addresses: the local Host
/// with its configuration, or the remote one with its address.
pub(crate) fn hostLabel(locale: &Locale, local: Option<&str>, server: &str) -> String {
    match local {
        Some(config) => {
            // The file name identifies the configuration; its directory is the caller's.
            // A path that ends in no file name is shown as given.
            let name = match std::path::Path::new(config).file_name() {
                Some(name) => name.to_string_lossy().into_owned(),
                None => config.to_owned(),
            };
            locale.t(M::HostLocal { config: &name })
        }
        None => locale.t(M::HostRemote { server }),
    }
}
/// Names the Host a command addresses, in one row on the error stream.
fn hostLine(locale: &Locale, local: Option<&str>, server: &str) -> Text {
    let mut text = Text::default();
    text.row(vec![dim(hostLabel(locale, local, server))]);
    text
}
async fn execute(
    matches: &ArgMatches,
    locale: &Locale,
    settings: &mut Settings,
    server: &str,
) -> Result<()> {
    if let Some(language) = matches.get_one::<String>("lang")
        && !crate::Registry::LANGUAGES.contains(&language.as_str())
    {
        return Err(Failure::new(
            "argument.language",
            format!(
                "Supported language codes: {}",
                crate::Registry::LANGUAGES.join(", ")
            ),
        ));
    }
    let (command, _, arguments) = invoked(matches)?;
    let operation = command.operation;
    let terminal = operation == Operation::Session(SessionOperation::TerminalOpen);
    if terminal {
        crate::Terminal::checkTerminal(matches.get_flag("json"))?;
    }
    if operation == Operation::LanguageSet {
        let language = value(arguments, "language")?;
        UpdateSettings(settings, |Fresh| Fresh.Language = Some(language.into()))?;
        crate::Output::line(Locale::new(language).t(M::LanguageSaved));
        return Ok(());
    }
    if operation == Operation::LocationSet {
        // The argument parser accepted both as degrees within their limits.
        let degrees = |name: &str| -> Result<f64> {
            value(arguments, name)?.parse().map_err(|_| {
                Failure::new(
                    "argument.degrees",
                    format!("{name} is not a number of degrees"),
                )
            })
        };
        let Location = crate::Sky::Location {
            latitude: degrees("latitude")?,
            longitude: degrees("longitude")?,
        };
        UpdateSettings(settings, |Fresh| Fresh.Location = Some(Location))?;
        crate::Output::line(locale.t(M::LocationSaved));
        return Ok(());
    }
    if let Operation::Identity(operation) = operation {
        let jsonMode = matches.get_flag("json");
        return Identity::execute(operation, arguments, locale, settings, jsonMode).await;
    }
    if operation == Operation::ProjectServe {
        return Dispatch::ProjectServe::run(arguments.get_flag("changes")).await;
    }
    if let Operation::Plugin(operation) = operation {
        return Dispatch::ProjectPlugins::execute(
            operation,
            arguments,
            locale,
            matches.get_flag("json"),
        )
        .await;
    }
    if let Operation::Task(operation) = operation {
        return Dispatch::ProjectTasks::execute(
            operation,
            arguments,
            locale,
            matches.get_flag("json"),
        );
    }
    // The pictures of the elements are this client's own; the other stage
    // commands work on the settings, which the Host keeps.
    if operation == Operation::Stage(StageOperation::Show) {
        Stage::showNamed(arguments, locale);
        return Ok(());
    }
    // The key file is the one the command names, else the one the
    // environment names, else this client's.
    let keyFile = match matches
        .get_one::<String>("keyFile")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("ARMILLARY_KEY_FILE").map(PathBuf::from))
    {
        Some(named) => named,
        None => keyPath()?,
    };
    if operation == Operation::Client(ClientOperation::Update)
        && let Some(automatic) = arguments.get_one::<String>("automatic")
    {
        let on = automatic == "on";
        UpdateSettings(settings, |Fresh| Fresh.AutomaticUpdate = Some(on))?;
        crate::Output::line(locale.t(if on {
            M::UpdateAutomaticOn
        } else {
            M::UpdateAutomaticOff
        }));
        return Ok(());
    }
    if let Operation::Client(operation) = operation {
        let jsonMode = matches.get_flag("json");
        return Client::execute(operation, arguments, locale, server, &keyFile, jsonMode).await;
    }
    if let Operation::Computer(operation) = operation {
        let jsonMode = matches.get_flag("json");
        return Computer::execute(operation, arguments, locale, server, &keyFile, jsonMode).await;
    }
    if operation == Operation::ProjectSsh {
        let opening = Remote::Opening {
            host: value(arguments, "host")?,
            directory: value(arguments, "directory")?,
        };
        return Remote::open(opening, locale, server, &keyFile).await;
    }
    if operation == Operation::AuthLogin {
        login(arguments, locale, server, &keyFile).await?;
        // The stored key belongs to this server, so later commands go there.
        if keyFile == keyPath()? {
            UpdateSettings(settings, |Fresh| Fresh.Server = Some(server.into()))?;
        }
        return Ok(());
    }
    if operation == Operation::AuthLogout {
        removeKey(&keyFile)?;
        if keyFile == keyPath()? && settings.Server.is_some() {
            UpdateSettings(settings, |Fresh| Fresh.Server = None)?;
        }
        crate::Output::line(locale.t(M::AuthLoggedOut));
        return Ok(());
    }
    if matches.get_one::<String>("local").is_some()
        && [
            SessionOperation::RunStart,
            SessionOperation::RunRetry,
            SessionOperation::WorkflowStart,
            SessionOperation::Compact,
        ]
        .map(Operation::Session)
        .contains(&operation)
        && arguments.get_flag("detach")
    {
        return Err(Failure::new(
            "argument.localDetach",
            "Local foreground execution cannot detach; use a server Host",
        ));
    }
    let client = if let Some(config) = matches.get_one::<String>("local") {
        ClientPort::local(std::path::Path::new(config)).await?
    } else {
        ClientPort::remote(server, &keyFile).await?
    };
    let result = async {
        let meta = client.discover().await?;
        let scope = if client.isLocal() { format!("local:{}",meta.serverInstanceId) }
                    else { format!("remote:{server}:{}",meta.serverInstanceId) };
        // The old global selection belongs only to the original default service.
        if !client.isLocal() && server == DEFAULT_SERVER
            && !settings.SelectedSessions.contains_key(&scope)
            && let Some(previous) = settings.SessionId.clone()
            && client.request(AppCommand::Session(SessionCommand::Snapshot(previous.clone()))).await.is_ok()
        {
            UpdateSettings(settings, |Fresh| { Fresh.SelectedSessions.entry(scope.clone()).or_insert(previous); })?;
        }
        if !matches.get_flag("json") && !terminal {
            crate::Output::showNotice(&hostLine(
                locale,
                matches.get_one::<String>("local").map(String::as_str),
                server,
            ));
        }
        // Idempotency keys belong to a principal, so a pending submission is
        // retried by any key of the principal that made it.
        let submissionScope=if client.isLocal(){format!("local:{}",meta.serverInstanceId)}
            else{format!("remote:{}:{}",meta.serverInstanceId,principalOf(&client).await?)};
        tokio::select! {
            result=executeCommand(matches,locale,settings,&client,&scope,&submissionScope)=>result,
            _=interrupted()=>{
                if !matches.get_flag("json") {crate::Output::notice(locale.t(if client.isLocal(){M::LocalStopped}else{M::Disconnected}));}
                Ok(())
            }
        }
    }.await;
    client.shutdown().await;
    result
}
/// The principal a remote client's key belongs to.
async fn principalOf(client: &ClientPort) -> Result<String> {
    let identity = client
        .request(AppCommand::ClientApi(Box::new(
            crate::Ports::ClientApiCommand::Identity,
        )))
        .await?;
    Ok(crate::Wire::text(&identity["principal"], "id")?.to_owned())
}
/// Reads a key, keeps it once the server accepts it, and names its principal.
async fn login(
    arguments: &ArgMatches,
    locale: &Locale,
    server: &str,
    keyFile: &std::path::Path,
) -> Result<()> {
    let key = crate::Gateway::readSecret(
        arguments.get_one::<String>("file").map(String::as_str),
        arguments.get_flag("stdin"),
        locale,
    )?;
    let client = ClientPort::Remote(crate::Transport::Client::withKey(server, &key)?);
    let identity = client
        .request(AppCommand::ClientApi(Box::new(
            crate::Ports::ClientApiCommand::Identity,
        )))
        .await?;
    storeKey(keyFile, &key)?;
    crate::Output::line(locale.t(M::AuthLoggedIn {
        principal: crate::Wire::text(&identity["principal"], "id")?,
        file: &keyFile.display().to_string(),
    }));
    Ok(())
}
/// The server addressed when neither `--server` nor `--local` is given: the
/// one the environment names, else the one signed in to, else this machine.
pub(crate) fn defaultServer() -> String {
    match std::env::var("ARMILLARIUM_URL") {
        Ok(server) => server,
        Err(_) => match SIGNED_IN.get() {
            Some(server) => server.clone(),
            None => DEFAULT_SERVER.into(),
        },
    }
}
static SIGNED_IN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
const DEFAULT_SERVER: &str = "http://127.0.0.1:8642";
/// Completes when the process is asked to stop, by Ctrl+C too when `keyboard` is set.
async fn interrupted() {
    #[cfg(unix)]
    {
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            tokio::select! {_=tokio::signal::ctrl_c()=>{},_=signal.recv()=>{}}
            return;
        }
    }
    // A listener that cannot be installed completes this too, and the command
    // then stops as it does when interrupted.
    let _ = tokio::signal::ctrl_c().await;
}
/// Sets the window that goes with every Run and input of this process.
fn compactionPin(matches: &clap::ArgMatches, locale: &Locale) -> Result<()> {
    use crate::CompactionWindow as window;
    let environment = std::env::var(window::ENVIRONMENT)
        .ok()
        .filter(|text| !text.trim().is_empty());
    let pin = if let Some(text) = environment {
        let Some((tokens, raised)) = window::fromEnvironment(&text) else {
            return Err(Failure::new(
                "argument.compactionWindow",
                locale.t(M::AutocompactInvalid { value: &text }),
            ));
        };
        if raised {
            eprintln!("{}", locale.t(M::AutocompactRaised { value: &text }));
        }
        Some(ArmillaryProtocol::CompactionWindowOverride {
            tokens,
            source: "environment".into(),
        })
    } else if let Some(text) = matches.get_one::<String>("autocompact") {
        let tokens = window::fromCommand(text).ok_or_else(|| {
            Failure::new(
                "argument.compactionWindow",
                locale.t(M::AutocompactInvalid { value: text }),
            )
        })?;
        Some(ArmillaryProtocol::CompactionWindowOverride {
            tokens,
            source: "launch".into(),
        })
    } else {
        None
    };
    window::setPin(pin);
    Ok(())
}
