//! Runs the command the table names. Each step returns the response still to
//! be printed, or nothing when it has written its own output.
mod catalog;
mod clientApi;
mod jobs;
mod project;
mod projectAsk;
pub(super) mod projectAuto;
mod projectBuddy;
mod projectCommands;
mod projectEditor;
mod projectHost;
pub(super) mod projectPlugins;
mod projectPreview;
pub(super) mod projectServe;
pub(super) mod projectTasks;
pub(super) use project::system as projectSystem;
mod resources;
mod sessions;
use super::{
    arguments::{number, value},
    commands::{CommandSpec, Operation, find},
    state::Settings,
};
use crate::{
    Locale,
    ports::{ClientPort, Command, SessionCommand},
    transport::{Failure, Result},
};
use clap::ArgMatches;
use serde_json::Value;

/// One parsed command line and the Host it addresses.
pub(super) struct Invocation<'a> {
    pub(super) root: &'a ArgMatches,
    /// Matches of the noun; modules that interpret their own verbs read these.
    pub(super) noun: &'a ArgMatches,
    /// Matches of the verb.
    pub(super) arguments: &'a ArgMatches,
    pub(super) session: Option<&'a str>,
    pub(super) command: &'static CommandSpec,
    pub(super) locale: &'a Locale,
    pub(super) client: &'a ClientPort,
    /// The address of the Host.
    pub(super) server: &'a str,
    pub(super) scope: &'a str,
    pub(super) submissionScope: &'a str,
    pub(super) jsonMode: bool,
}
impl Invocation<'_> {
    fn text(&self, key: &str) -> Result<&str> {
        if key == "session" {
            return self
                .session
                .ok_or_else(|| Failure::new("argument.session", "Select a Session"));
        }
        value(self.arguments, key)
    }
    fn number(&self, key: &str, default: u64) -> Result<u64> {
        number(self.arguments, key, default)
    }
    fn optional(&self, key: &str) -> Option<&str> {
        if key == "session" {
            return self.session;
        }
        self.arguments
            .try_get_one::<String>(key)
            .ok()
            .flatten()
            .map(String::as_str)
    }
    /// Prints a module's response as JSON or through its formatter.
    fn show(
        &self,
        response: &Value,
        format: fn(&Value, &Locale, Option<usize>) -> Result<crate::present::Text>,
    ) -> Result<()> {
        if self.jsonMode {
            crate::output::line(response);
        } else {
            crate::output::show(&format(response, self.locale, crate::output::columns())?);
        }
        Ok(())
    }
}
/// The command a parsed line names, with the matches of its noun and verb.
pub(super) fn invoked(
    matches: &ArgMatches,
) -> Result<(&'static CommandSpec, &ArgMatches, &ArgMatches)> {
    let required = || Failure::new("argument.command", "Command is required");
    let (noun, nounMatches) = matches.subcommand().ok_or_else(required)?;
    let (verb, arguments) = nounMatches.subcommand().ok_or_else(required)?;
    let command =
        find(noun, verb).ok_or_else(|| Failure::new("argument.command", "Unknown command"))?;
    Ok((command, nounMatches, arguments))
}
pub(super) async fn executeCommand(
    matches: &ArgMatches,
    locale: &Locale,
    settings: &mut Settings,
    client: &ClientPort,
    server: &str,
    scope: &str,
    submissionScope: &str,
) -> Result<()> {
    let (command, noun, arguments) = invoked(matches)?;
    let session = match command
        .parameters
        .iter()
        .find(|parameter| parameter.name == "session")
    {
        Some(parameter) => {
            let selected = settings.selectedSessions.get(scope).map(String::as_str);
            if let Some(reference) = arguments.get_one::<String>("session") {
                Some(resolveSession(client, reference, selected).await?)
            } else if parameter.unless.is_none() {
                selected.map(str::to_owned)
            } else {
                None
            }
        }
        None => None,
    };
    let invocation = Invocation {
        root: matches,
        noun,
        arguments,
        session: session.as_deref(),
        command,
        locale,
        client,
        server,
        scope,
        submissionScope,
        jsonMode: matches.get_flag("json"),
    };
    let response = match command.operation {
        Operation::ProjectOpen => {
            project::run(&invocation, settings).await?;
            None
        }
        Operation::Session(operation) => {
            sessions::execute(&invocation, operation, settings).await?
        }
        Operation::Job(operation) => jobs::execute(&invocation, operation).await?,
        Operation::Catalog(operation) => catalog::execute(&invocation, operation).await?,
        Operation::Module(module) => resources::execute(&invocation, module).await?,
        Operation::Stage(operation) => {
            super::stage::execute(
                operation,
                arguments,
                locale,
                settings,
                client,
                invocation.jsonMode,
            )
            .await?;
            None
        }
        Operation::AutoMode(crate::app::commands::AutoModeOperation::Critique) => {
            projectAuto::critique(&invocation, settings.autoMode.as_ref()).await?;
            None
        }
        // These are complete before a Host is contacted.
        Operation::Task(_)
        | Operation::ProjectServe
        | Operation::ProjectSystem
        | Operation::ProjectSsh
        | Operation::Plugin(_)
        | Operation::Identity(_)
        | Operation::Client(_)
        | Operation::AutoMode(_)
        | Operation::LanguageSet
        | Operation::LocationSet
        | Operation::AuthLogin
        | Operation::AuthLogout => None,
    };
    if let Some(response) = response {
        if invocation.jsonMode {
            crate::output::line(
                serde_json::to_string_pretty(&response)
                    .map_err(|error| Failure::new("protocol.json", error.to_string()))?,
            );
        } else {
            crate::output::show(&crate::views::response(
                locale,
                command,
                &response,
                crate::output::columns(),
            )?);
        }
    }
    Ok(())
}

pub(crate) async fn resolveSession(
    client: &ClientPort,
    reference: &str,
    selected: Option<&str>,
) -> Result<String> {
    if reference == "." {
        return selected
            .map(str::to_owned)
            .ok_or_else(|| Failure::new("argument.session", "Select a Session"));
    }
    crate::transport::segment(reference)?;
    if uuid::Uuid::try_parse(reference).is_ok()
        || reference.strip_prefix("branch-").is_some_and(|digest| {
            digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
    {
        return Ok(reference.to_owned());
    }
    let response = client
        .request(Command::Session(SessionCommand::List))
        .await?;
    let sessions = response
        .as_array()
        .ok_or_else(|| Failure::new("protocol.invalid", "Expected Session list"))?;
    let mut matches = Vec::new();
    for session in sessions {
        let id = crate::wire::text(session, "id")?;
        if id == reference {
            return Ok(id.to_owned());
        }
        if id.starts_with(reference) {
            matches.push(id);
        }
    }
    match matches.as_slice() {
        [id] => Ok((*id).to_owned()),
        [] => Err(Failure::new(
            "session.notFound",
            "No visible Session matches",
        )),
        _ => {
            let mut failure = Failure::new(
                "argument.sessionAmbiguous",
                "Prefix matches more than one Session",
            );
            failure.params["sessions"] = serde_json::json!(matches);
            Err(failure)
        }
    }
}
/// Reads a request file of at most `limit` bytes as JSON.
async fn requestFile(path: &str, limit: u64, subject: &str) -> Result<Value> {
    use tokio::io::AsyncReadExt;
    let mut bytes = Vec::new();
    tokio::fs::File::open(path)
        .await
        .map_err(|error| Failure::new("argument.file", error.to_string()))?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|error| Failure::new("argument.file", error.to_string()))?;
    if bytes.len() as u64 > limit {
        return Err(Failure::new(
            "argument.file",
            format!("{subject} exceeds {} KiB", limit / 1024),
        ));
    }
    serde_json::from_slice(&bytes).map_err(|error| Failure::new("argument.json", error.to_string()))
}
fn valid(schema: &str, response: &Value) -> Result<()> {
    armillaryProtocol::validate(schema, response)
        .map_err(|error| Failure::new("protocol.invalid", error))
}
