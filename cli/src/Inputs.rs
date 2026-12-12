use crate::App::Submission::{BashScript, InputDirectory, InputSubmission};
use crate::{
    Locale,
    Messages::Message as M,
    Ports::{ClientPort, Command, InputCommand, SessionCommand},
    Transport::{Failure, Result},
    Wire::Text,
};
use ArmillaryProtocol::{InputPriority, SessionInputRequest};
use serde_json::{Value, json};

pub fn Priority(Text: &str) -> Result<InputPriority> {
    let Declared = ["Now", "Next", "Later"]
        .into_iter()
        .find(|Name| Name.eq_ignore_ascii_case(Text))
        .unwrap_or(Text);
    serde_json::from_value(json!(Declared))
        .map_err(|_| Failure::New("Input.Priority", "Expected now, next or later"))
}
pub fn SourceLabel(Source: &Value) -> Option<M<'_>> {
    let Id = Source["TaskId"].as_str()?;
    Some(match Source["Kind"].as_str() {
        Some("Session") => M::SessionMessageSource {
            Id: Source["SessionId"].as_str().unwrap_or(Id),
        },
        Some("JobNotice") => M::JobNoticeSource { Id },
        Some("Hook") => M::HookSource { Id },
        _ => M::CronSource { Id },
    })
}
pub use ArmillaryClient::ResponseIdentity::ValidateInputResponse as ValidateResponse;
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
        let Pending = if Verb == "Retry" {
            Submission
                .Pending()?
                .ok_or_else(|| Failure::New("Submission.Empty", "No queued submission"))?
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
            let Snapshot = Client
                .Request(Command::Session(SessionCommand::Snapshot(Session.clone())))
                .await?;
            let (Input, Skill) = crate::Skills::Input(Input, Some(&Snapshot))?;
            Submission.Prepare(
                SessionInputRequest {
                    WhenOnline: None,
                    CompactionWindow: None,
                    Skill,
                    Input,
                    Priority: Priority(Arguments.get_one::<String>("Priority").expect("default"))?,
                    Attachments: None,
                },
                Arguments.get_one::<String>("Key").cloned(),
            )?
        };
        return Submission.Submit(Client, &Pending).await;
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
