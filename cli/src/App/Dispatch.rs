//! Runs the command the table names. Each step returns the response still to
//! be printed, or nothing when it has written its own output.
mod Catalog;
mod ClientApi;
pub(crate) mod Desk;
mod DeviceServe;
mod Jobs;
mod ProjectBuddy;
pub(crate) mod ProjectEditor;
mod ProjectImport;
pub(super) mod ProjectPlugins;
pub(super) mod ProjectServe;
pub(super) mod ProjectTasks;
mod Resources;
mod Sessions;
mod Stdio;
use super::{
    Arguments::{Number, Value},
    Commands::{CommandSpec, Find, Operation},
    State::Settings,
};
use crate::{
    Locale,
    Ports::{ClientPort, Command, SessionCommand},
    Transport::{Failure, Result},
};
use clap::ArgMatches;
use serde_json::Value;

/// A failure of what works on a folder of this device.
fn FolderFault(Error: impl std::fmt::Display) -> Failure {
    Failure::New("Project.Failed", Error.to_string())
}

/// One parsed command line and the Host it addresses.
pub(super) struct Invocation<'a> {
    pub(super) Root: &'a ArgMatches,
    /// Matches of the noun; modules that interpret their own verbs read these.
    pub(super) Noun: &'a ArgMatches,
    /// Matches of the verb.
    pub(super) Arguments: &'a ArgMatches,
    pub(super) Session: Option<&'a str>,
    pub(super) Command: &'static CommandSpec,
    pub(super) Locale: &'a Locale,
    pub(super) Client: &'a ClientPort,
    pub(super) Scope: &'a str,
    pub(super) SubmissionScope: &'a str,
    pub(super) JsonMode: bool,
}
impl Invocation<'_> {
    fn Text(&self, Key: &str) -> Result<&str> {
        if Key == "Session" {
            return self
                .Session
                .ok_or_else(|| Failure::New("Argument.Session", "Select a Session"));
        }
        Value(self.Arguments, Key)
    }
    fn Number(&self, Key: &str, Default: u64) -> Result<u64> {
        Number(self.Arguments, Key, Default)
    }
    fn Optional(&self, Key: &str) -> Option<&str> {
        if Key == "Session" {
            return self.Session;
        }
        self.Arguments
            .try_get_one::<String>(Key)
            .ok()
            .flatten()
            .map(String::as_str)
    }
    /// Prints a module's response as JSON or through its formatter.
    fn Show(
        &self,
        Response: &Value,
        Format: fn(&Value, &Locale, Option<usize>) -> Result<crate::Present::Text>,
    ) -> Result<()> {
        if self.JsonMode {
            crate::Output::Line(Response);
        } else {
            crate::Output::Show(&Format(Response, self.Locale, crate::Output::Columns())?);
        }
        Ok(())
    }
}
/// The command a parsed line names, with the matches of its noun and verb.
pub(super) fn Invoked(
    Matches: &ArgMatches,
) -> Result<(&'static CommandSpec, &ArgMatches, &ArgMatches)> {
    let Required = || Failure::New("Argument.Command", "Command is required");
    let (Noun, NounMatches) = Matches.subcommand().ok_or_else(Required)?;
    let (Verb, Arguments) = NounMatches.subcommand().ok_or_else(Required)?;
    let Command =
        Find(Noun, Verb).ok_or_else(|| Failure::New("Argument.Command", "Unknown command"))?;
    Ok((Command, NounMatches, Arguments))
}
pub(super) async fn ExecuteCommand(
    Matches: &ArgMatches,
    Locale: &Locale,
    Settings: &mut Settings,
    Client: &ClientPort,
    Scope: &str,
    SubmissionScope: &str,
) -> Result<()> {
    let (Command, Noun, Arguments) = Invoked(Matches)?;
    let Session = match Command
        .Parameters
        .iter()
        .find(|Parameter| Parameter.Name == "Session")
    {
        Some(Parameter) => {
            let Selected = Settings.SelectedSessions.get(Scope).map(String::as_str);
            if let Some(Reference) = Arguments.get_one::<String>("Session") {
                Some(ResolveSession(Client, Reference, Selected).await?)
            } else if Parameter.Unless.is_none() {
                Selected.map(str::to_owned)
            } else {
                None
            }
        }
        None => None,
    };
    let Invocation = Invocation {
        Root: Matches,
        Noun,
        Arguments,
        Session: Session.as_deref(),
        Command,
        Locale,
        Client,
        Scope,
        SubmissionScope,
        JsonMode: Matches.get_flag("Json"),
    };
    let Response = match Command.Operation {
        Operation::Session(Operation) => {
            Sessions::Execute(&Invocation, Operation, Settings).await?
        }
        Operation::Job(Operation) => Jobs::Execute(&Invocation, Operation).await?,
        Operation::Catalog(Operation) => Catalog::Execute(&Invocation, Operation).await?,
        Operation::Module(Module) => Resources::Execute(&Invocation, Module).await?,
        Operation::Stage(Operation) => {
            super::Stage::Execute(
                Operation,
                Arguments,
                Locale,
                Settings,
                Client,
                Invocation.JsonMode,
            )
            .await?;
            None
        }
        // These are complete before a Host is contacted.
        Operation::Task(_)
        | Operation::ProjectServe
        | Operation::ProjectSsh
        | Operation::Plugin(_)
        | Operation::Identity(_)
        | Operation::Client(_)
        | Operation::Device(_)
        | Operation::LanguageSet
        | Operation::LocationSet
        | Operation::AuthLogin
        | Operation::AuthLogout => None,
    };
    if let Some(Response) = Response {
        if Invocation.JsonMode {
            crate::Output::Line(
                serde_json::to_string_pretty(&Response)
                    .map_err(|Error| Failure::New("Protocol.Json", Error.to_string()))?,
            );
        } else {
            crate::Output::Show(&crate::Views::Response(
                Locale,
                Command,
                &Response,
                crate::Output::Columns(),
            )?);
        }
    }
    Ok(())
}

pub(crate) async fn ResolveSession(
    Client: &ClientPort,
    Reference: &str,
    Selected: Option<&str>,
) -> Result<String> {
    if Reference == "." {
        return Selected
            .map(str::to_owned)
            .ok_or_else(|| Failure::New("Argument.Session", "Select a Session"));
    }
    crate::Transport::Segment(Reference)?;
    if uuid::Uuid::try_parse(Reference).is_ok()
        || Reference.strip_prefix("branch-").is_some_and(|Digest| {
            Digest.len() == 64 && Digest.bytes().all(|Byte| Byte.is_ascii_hexdigit())
        })
    {
        return Ok(Reference.to_owned());
    }
    let Response = Client
        .Request(Command::Session(SessionCommand::List))
        .await?;
    let Sessions = Response
        .as_array()
        .ok_or_else(|| Failure::New("Protocol.Invalid", "Expected Session list"))?;
    let mut Matches = Vec::new();
    for Session in Sessions {
        let Id = crate::Wire::Text(Session, "Id")?;
        if Id == Reference {
            return Ok(Id.to_owned());
        }
        if Id.starts_with(Reference) {
            Matches.push(Id);
        }
    }
    match Matches.as_slice() {
        [Id] => Ok((*Id).to_owned()),
        [] => Err(Failure::New(
            "Session.NotFound",
            "No visible Session matches",
        )),
        _ => {
            let mut Failure = Failure::New(
                "Argument.SessionAmbiguous",
                "Prefix matches more than one Session",
            );
            Failure.Params["Sessions"] = serde_json::json!(Matches);
            Err(Failure)
        }
    }
}
/// Reads a request file of at most `limit` bytes as JSON.
async fn RequestFile(Path: &str, Limit: u64, Subject: &str) -> Result<Value> {
    use tokio::io::AsyncReadExt;
    let mut Bytes = Vec::new();
    tokio::fs::File::open(Path)
        .await
        .map_err(|Error| Failure::New("Argument.File", Error.to_string()))?
        .take(Limit + 1)
        .read_to_end(&mut Bytes)
        .await
        .map_err(|Error| Failure::New("Argument.File", Error.to_string()))?;
    if Bytes.len() as u64 > Limit {
        return Err(Failure::New(
            "Argument.File",
            format!("{Subject} exceeds {} KiB", Limit / 1024),
        ));
    }
    serde_json::from_slice(&Bytes).map_err(|Error| Failure::New("Argument.Json", Error.to_string()))
}
fn Valid(Schema: &str, Response: &Value) -> Result<()> {
    ArmillaryProtocol::ValidateDocument(Schema, Response)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error))
}
