use crate::App::Submission::{InputSubmission, bashScript, inputDirectory};
use crate::{
    Locale,
    Messages::Message as M,
    Ports::{ClientPort, Command, InputCommand, SessionCommand},
    Transport::{Failure, Result},
    Wire::text,
};
use ArmillaryProtocol::{InputPriority, SessionInputRequest};
use serde_json::{Value, json};

pub fn priority(text: &str) -> Result<InputPriority> {
    serde_json::from_value(json!(text))
        .map_err(|_| Failure::new("input.priority", "Expected now, next or later"))
}
pub fn sourceLabel(source: &Value) -> Option<M<'_>> {
    let id = source["taskId"].as_str()?;
    Some(match source["kind"].as_str() {
        Some("jobNotice") => M::JobNoticeSource { id },
        Some("hook") => M::HookSource { id },
        _ => M::CronSource { id },
    })
}
pub use ArmillaryClient::ResponseIdentity::ValidateInputResponse as validateResponse;
/// The text of a `SessionInputList`, one `SessionInput`, or a pending submission.
pub fn format(value: &Value, locale: &Locale) -> Result<String> {
    let mut lines = vec![locale.t(M::Inputs), locale.t(M::InputQueueHelp)];
    if let Some(code) = value["blockedReason"].as_str() {
        lines.push(locale.t(M::InputHold { code }));
    }
    if value["pending"]
        .as_array()
        .is_some_and(|items| items.is_empty())
    {
        lines.push(locale.t(M::InputEmpty));
    }
    let items: Vec<&Value> = if value.get("id").is_some() {
        vec![value]
    } else {
        ["pending", "recent"]
            .iter()
            .flat_map(|key| value[key].as_array().into_iter().flatten())
            .collect()
    };
    for item in items {
        if let Some(label) = sourceLabel(&item["source"]) {
            lines.push(locale.t(label));
        }
        let timing = match crate::Wire::decode(&item["request"]["priority"])? {
            InputPriority::Now => M::InputNow,
            InputPriority::Later => M::InputLater,
            InputPriority::Next => M::InputNext,
        };
        lines.push(format!(
            "\n{} · {} · {}\n{}",
            text(item, "id")?,
            locale.state(text(item, "state")?),
            locale.t(timing),
            text(&item["request"], "input")?
        ));
        if let Some(run) = item["runId"].as_str() {
            lines.push(format!("{}: {run}", locale.t(M::RunId)));
        }
    }
    lines.push(locale.t(M::InputCommands));
    Ok(crate::Output::printable(&lines.join("\n")))
}
pub async fn execute(
    client: &ClientPort,
    noun: &clap::ArgMatches,
    session: &str,
    scope: &str,
) -> Result<Value> {
    let (verb, arguments) = noun
        .subcommand()
        .ok_or_else(|| Failure::new("argument.command", "Queue command required"))?;
    let session = session.to_owned();
    if matches!(verb, "send" | "retry" | "pending") {
        let submission = InputSubmission::open(&inputDirectory()?, scope, &session)?;
        if verb == "pending" {
            return Ok(json!({"pending":submission.pending()?}));
        }
        let pending = if verb == "retry" {
            submission
                .pending()?
                .ok_or_else(|| Failure::new("submission.empty", "No queued submission"))?
        } else {
            let input = if let Some(path) = arguments.get_one::<String>("file") {
                tokio::fs::read_to_string(path)
                    .await
                    .map_err(|error| Failure::new("argument.file", error.to_string()))?
            } else {
                arguments
                    .get_one::<String>("input")
                    .cloned()
                    .ok_or_else(|| Failure::new("argument.missing", "input"))?
            };
            if bashScript(&input).is_some() {
                return Err(Failure::new(
                    "request.invalid",
                    "Submit Bash mode through run start",
                ));
            }
            let snapshot = client
                .request(Command::Session(SessionCommand::Snapshot(session.clone())))
                .await?;
            let (input, skill) = crate::Skills::input(input, Some(&snapshot))?;
            submission.prepare(
                SessionInputRequest {
                    whenOnline: None,
                    compactionWindow: None,
                    skill,
                    input,
                    priority: priority(arguments.get_one::<String>("priority").expect("default"))?,
                    attachments: None,
                },
                arguments.get_one::<String>("key").cloned(),
            )?
        };
        return submission.submit(client, &pending).await;
    }
    client
        .request(Command::Input(match verb {
            "list" => InputCommand::List { session },
            "get" => InputCommand::Get {
                session,
                id: arguments.get_one::<String>("id").expect("required").clone(),
            },
            "withdraw" => InputCommand::Withdraw {
                session,
                id: arguments.get_one::<String>("id").expect("required").clone(),
            },
            _ => return Err(Failure::new("argument.command", "Unknown queue command")),
        }))
        .await
}
