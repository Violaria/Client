use crate::App::Submission::{BashScript, InputDirectory, InputSubmission};
use crate::{
    Locale,
    Messages::Message as M,
    Ports::{ClientPort, Command, InputCommand},
    Transport::{Failure, Result},
    Wire::Text,
};
use ArmillaryProtocol::InputPriority;
use serde_json::{Value, json};

pub use ArmillaryClientOrchestration::Slash::Priority;
pub fn SourceLabel(Source: &Value) -> Option<M<'_>> {
    let Id = Source["TaskId"].as_str()?;
    Some(match Source["Kind"].as_str() {
        Some("Session") => M::SessionMessageSource {
            Id: crate::Present::LabelOr(&Source["SessionId"], Id),
        },
        Some("JobNotice") => M::JobNoticeSource { Id },
        Some("Hook") => M::HookSource { Id },
        _ => M::CronSource { Id },
    })
}
pub use ArmillaryClientCore::ResponseIdentity::ValidateInputResponse as ValidateResponse;
/// The text of a `SessionInputList`, one `SessionInput`, or a pending submission.
pub fn Format(Value: &Value, Locale: &Locale) -> Result<String> {
    let mut Lines = vec![Locale.T(M::Inputs), Locale.T(M::InputQueueHelp)];
    if let Some(Code) = Value["BlockedReason"].as_str() {
        Lines.push(Locale.T(M::InputHold { Code }));
    }
    if Value["Pending"]
        .as_array()
        .is_some_and(|Items| Items.is_empty())
    {
        Lines.push(Locale.T(M::InputEmpty));
    }
    let Items: Vec<&Value> = if Value.get("Id").is_some() {
        vec![Value]
    } else {
        ["Pending", "Recent"]
            .iter()
            .flat_map(|Key| Value[Key].as_array().into_iter().flatten())
            .collect()
    };
    for Item in Items {
        if let Some(Label) = SourceLabel(&Item["Source"]) {
            Lines.push(Locale.T(Label));
        }
        let Timing = match crate::Wire::Decode(&Item["Request"]["Priority"])? {
            InputPriority::Now => M::InputNow,
            InputPriority::Later => M::InputLater,
            InputPriority::Next => M::InputNext,
        };
        Lines.push(format!(
            "\n{} · {} · {}\n{}",
            Text(Item, "Id")?,
            Locale.State(Text(Item, "State")?),
            Locale.T(Timing),
            Text(&Item["Request"], "Input")?
        ));
        if let Some(Run) = Item["RunId"].as_str() {
            Lines.push(format!("{}: {Run}", Locale.T(M::RunId)));
        }
    }
    Lines.push(Locale.T(M::InputCommands));
    Ok(crate::Output::Printable(&Lines.join("\n")))
}
pub async fn Execute(
    Client: &ClientPort,
    Noun: &clap::ArgMatches,
    Session: &str,
    Scope: &str,
) -> Result<Value> {
    let (Verb, Arguments) = Noun
        .subcommand()
        .ok_or_else(|| Failure::New("Argument.Command", "Queue command required"))?;
    let Session = Session.to_owned();
    if matches!(Verb, "Send" | "Retry" | "Pending") {
        let Submission = InputSubmission::Open(&InputDirectory()?, Scope, &Session)?;
        if Verb == "Pending" {
            return Ok(json!({"Pending":Submission.Pending()?}));
        }
        let Request = if Verb == "Retry" {
            None
        } else {
            let Input = if let Some(Path) = Arguments.get_one::<String>("File") {
                tokio::fs::read_to_string(Path)
                    .await
                    .map_err(|Error| Failure::New("Argument.File", Error.to_string()))?
            } else {
                Arguments
                    .get_one::<String>("Input")
                    .cloned()
                    .ok_or_else(|| Failure::New("Argument.Missing", "Input"))?
            };
            if BashScript(&Input).is_some() {
                return Err(Failure::New(
                    "Request.Invalid",
                    "Submit Bash mode through run start",
                ));
            }
            let Conversation =
                ArmillaryClientOrchestration::Conversation::Open(Client, &Session).await?;
            Some(Conversation.Queue(
                Input,
                Priority(Arguments.get_one::<String>("Priority").expect("default"))?,
                None,
            )?)
        };
        return ArmillaryClientOrchestration::Outbox::Prepared::New(
            Submission,
            Request,
            if Verb == "Send" {
                Arguments.get_one::<String>("Key").cloned()
            } else {
                None
            },
        )?
        .Send(Client)
        .await;
    }
    Client
        .Request(Command::Input(match Verb {
            "List" => InputCommand::List { Session },
            "Get" => InputCommand::Get {
                Session,
                Id: Arguments.get_one::<String>("Id").expect("required").clone(),
            },
            "Withdraw" => InputCommand::Withdraw {
                Session,
                Id: Arguments.get_one::<String>("Id").expect("required").clone(),
            },
            _ => return Err(Failure::New("Argument.Command", "Unknown queue command")),
        }))
        .await
}
