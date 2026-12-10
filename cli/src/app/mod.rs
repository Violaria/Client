pub(crate) mod arguments;
mod client;
pub(crate) use client::RELEASE_NOTES;
pub(crate) mod commands;
mod completion;
pub(crate) mod configuration;
mod dispatch;
mod help;
mod identity;
pub mod observation;
pub(crate) mod observe;
mod remote;
mod stage;
pub(crate) mod state;
pub mod submission;
mod update;
use crate::{
    Locale,
    messages::Message as M,
    ports::{ClientPort, Command as AppCommand, SessionCommand},
    present::{Detail, Role, Text, dim, plain, span},
    transport::{Failure, Result},
};
use arguments::*;
use clap::ArgMatches;
use commands::{AutoModeOperation, ClientOperation, Operation, SessionOperation, StageOperation};
pub(crate) use dispatch::resolveSession;
use dispatch::{executeCommand, invoked};
use serde_json::json;
use state::*;
use std::path::PathBuf;
pub(crate) use update::Watch as Updates;
pub async fn run() {
    update::remember();
    let args = help::written(std::env::args().collect());
    let mut settings = match loadSettings() {
        Ok(settings) => settings,
        Err(error) => {
            let locale = Locale::new(&selectedLanguage(&args, &Settings::default()));
            if jsonRequested(&args) {
                crate::output::line(faultDocument(&error));
            } else {
                presentFault(&locale, &error, "");
            }
            std::process::exit(FAULT_EXIT);
        }
    };
    let language = selectedLanguage(&args, &settings);
    let locale = Locale::new(&language);
    let arguments = args.clone();
    if help::requested(&arguments) {
        crate::output::show(&help::of(&locale, &arguments));
        return;
    }
    let matches = match cli(&locale).try_get_matches_from(args) {
        Ok(matches) => matches,
        Err(error) => {
            let fault = usageFault(&error);
            if jsonRequested(&arguments) {
                crate::output::line(faultDocument(&fault));
            } else {
                let mut text = faultText(&locale, &fault, "");
                text.blank();
                text.row(vec![
                    dim(locale.t(M::Usage)),
                    plain("  "),
                    plain(help::reachedUsage(&locale, &arguments)),
                ]);
                text.row(vec![dim(locale.t(M::HelpMore {
                    command: &help::helpCommand(&arguments).replace(" --help", ""),
                }))]);
                crate::output::showNotice(&text);
            }
            std::process::exit(USAGE_EXIT);
        }
    };
    if matches.get_flag("version") {
        crate::output::line(format_args!("Armillary CLI {}", env!("CARGO_PKG_VERSION")));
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
                crate::output::show(&help::root(&locale));
                return;
            }
        }
    };
    if let Some(server) = &settings.server {
        // Set once, before anything asks for the server.
        SIGNED_IN.set(server.clone()).ok();
    }
    // The environment window comes before the launch flag; neither is saved.
    if let Err(error) = compactionPin(&matches, &locale) {
        presentFault(&locale, &error, &defaultServer());
        std::process::exit(FAULT_EXIT);
    }
    crate::approvalMode::setAnonymous(matches.get_flag("anonymous"));
    crate::approvalMode::set(
        matches.get_flag("approveAll"),
        settings.approvalMode == Some(armillaryProtocol::ApprovalMode::ApproveAll),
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
            client::record(&name, &error).ok();
        }
        if matches.get_flag("json") {
            crate::output::line(faultDocument(&error));
        } else {
            presentFault(&locale, &error, server);
        }
        std::process::exit(FAULT_EXIT);
    }
    // A read of the terminal that Ctrl+C left waiting would hold the process open.
    if invoked(&matches).is_ok_and(|(command, ..)| command.operation == Operation::ProjectOpen) {
        std::process::exit(0);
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
    crate::output::showNotice(&faultText(locale, error, server));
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
        && !crate::registry::LANGUAGES.contains(&language.as_str())
    {
        return Err(Failure::new(
            "argument.language",
            format!(
                "Supported language codes: {}",
                crate::registry::LANGUAGES.join(", ")
            ),
        ));
    }
    let (command, _, arguments) = invoked(matches)?;
    let operation = command.operation;
    let terminal = operation == Operation::Session(SessionOperation::TerminalOpen);
    if terminal {
        crate::terminal::checkTerminal(matches.get_flag("json"))?;
    }
    if operation == Operation::LanguageSet {
        let language = value(arguments, "language")?;
        settings.language = Some(language.into());
        saveSettings(settings)?;
        crate::output::line(Locale::new(language).t(M::LanguageSaved));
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
        settings.location = Some(crate::sky::Location {
            latitude: degrees("latitude")?,
            longitude: degrees("longitude")?,
        });
        saveSettings(settings)?;
        crate::output::line(locale.t(M::LocationSaved));
        return Ok(());
    }
    if let Operation::Identity(operation) = operation {
        let jsonMode = matches.get_flag("json");
        return identity::execute(operation, arguments, locale, settings, jsonMode).await;
    }
    if operation == Operation::ProjectServe {
        return dispatch::projectServe::run(arguments.get_flag("changes")).await;
    }
    if operation == Operation::ProjectSystem {
        return dispatch::projectSystem(arguments.get_flag("brief"), arguments.get_flag("bare"));
    }
    if let Operation::Plugin(operation) = operation {
        return dispatch::projectPlugins::execute(
            operation,
            arguments,
            locale,
            matches.get_flag("json"),
        )
        .await;
    }
    if let Operation::Task(operation) = operation {
        return dispatch::projectTasks::execute(
            operation,
            arguments,
            locale,
            matches.get_flag("json"),
        );
    }
    if let Operation::AutoMode(operation) = operation
        && operation != AutoModeOperation::Critique
    {
        return dispatch::projectAuto::show(operation);
    }
    // The pictures of the elements are this client's own; the other stage
    // commands work on the settings, which the Host keeps.
    if operation == Operation::Stage(StageOperation::Show) {
        stage::showNamed(arguments, locale);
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
        settings.automaticUpdate = Some(on);
        saveSettings(settings)?;
        crate::output::line(locale.t(if on {
            M::UpdateAutomaticOn
        } else {
            M::UpdateAutomaticOff
        }));
        return Ok(());
    }
    if let Operation::Client(operation) = operation {
        let jsonMode = matches.get_flag("json");
        return client::execute(operation, arguments, locale, server, &keyFile, jsonMode).await;
    }
    if operation == Operation::ProjectSsh {
        let mut options = Vec::new();
        if let Some(model) = arguments.get_one::<String>("model") {
            options.extend(["--model".into(), model.clone()]);
        }
        for name in ["auto", "brief", "bare"] {
            if arguments.get_flag(name) {
                options.push(format!("--{name}"));
            }
        }
        let opening = remote::Opening {
            host: value(arguments, "host")?,
            directory: value(arguments, "directory")?,
            options,
        };
        return remote::open(opening, locale, server, &keyFile).await;
    }
    if operation == Operation::AuthLogin {
        login(arguments, locale, server, &keyFile).await?;
        // The stored key belongs to this server, so later commands go there.
        if keyFile == keyPath()? {
            settings.server = Some(server.into());
            saveSettings(settings)?;
        }
        return Ok(());
    }
    if operation == Operation::AuthLogout {
        removeKey(&keyFile)?;
        if keyFile == keyPath()? && settings.server.take().is_some() {
            saveSettings(settings)?;
        }
        crate::output::line(locale.t(M::AuthLoggedOut));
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
            && !settings.selectedSessions.contains_key(&scope)
            && let Some(previous) = settings.sessionId.clone()
            && client.request(AppCommand::Session(SessionCommand::Snapshot(previous.clone()))).await.is_ok()
        {
            settings.selectedSessions.insert(scope.clone(), previous);
            saveSettings(settings)?;
        }
        if !matches.get_flag("json") && !terminal && operation != Operation::ProjectOpen {
            crate::output::showNotice(&hostLine(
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
            result=executeCommand(matches,locale,settings,&client,server,&scope,&submissionScope)=>result,
            _=interrupted(operation != Operation::ProjectOpen)=>{
                if !matches.get_flag("json") {crate::output::notice(locale.t(if client.isLocal(){M::LocalStopped}else{M::Disconnected}));}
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
            crate::ports::ClientApiCommand::Identity,
        )))
        .await?;
    Ok(crate::wire::text(&identity["principal"], "id")?.to_owned())
}
/// Reads a key, keeps it once the server accepts it, and names its principal.
async fn login(
    arguments: &ArgMatches,
    locale: &Locale,
    server: &str,
    keyFile: &std::path::Path,
) -> Result<()> {
    let key = crate::gateway::readSecret(
        arguments.get_one::<String>("file").map(String::as_str),
        arguments.get_flag("stdin"),
        locale,
    )?;
    let client = ClientPort::Remote(crate::transport::Client::withKey(server, &key)?);
    let identity = client
        .request(AppCommand::ClientApi(Box::new(
            crate::ports::ClientApiCommand::Identity,
        )))
        .await?;
    storeKey(keyFile, &key)?;
    crate::output::line(locale.t(M::AuthLoggedIn {
        principal: crate::wire::text(&identity["principal"], "id")?,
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
async fn interrupted(keyboard: bool) {
    #[cfg(unix)]
    {
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            tokio::select! {_=tokio::signal::ctrl_c(),if keyboard=>{},_=signal.recv()=>{}}
            return;
        }
    }
    if !keyboard {
        return std::future::pending().await;
    }
    // A listener that cannot be installed completes this too, and the command
    // then stops as it does when interrupted.
    let _ = tokio::signal::ctrl_c().await;
}
/// Sets the window that goes with every Run and input of this process.
fn compactionPin(matches: &clap::ArgMatches, locale: &Locale) -> Result<()> {
    use crate::compactionWindow as window;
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
        Some(armillaryProtocol::CompactionWindowOverride {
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
        Some(armillaryProtocol::CompactionWindowOverride {
            tokens,
            source: "launch".into(),
        })
    } else {
        None
    };
    window::setPin(pin);
    Ok(())
}
