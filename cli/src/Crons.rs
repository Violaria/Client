use crate::App::Submission::{CronSubmission, cronDirectory};
use crate::{
    Locale,
    Ports::{ClientPort, Command, CronCommand, SessionCommand},
    Transport::{Failure, Result},
};
use ArmillaryProtocol::{SessionCronRequest, ValidateDocument};
use serde_json::{Value, json};
pub fn request(bytes: &[u8]) -> Result<SessionCronRequest> {
    if bytes.len() > 131072 {
        return Err(Failure::new(
            "argument.file",
            "Cron request exceeds 128 KiB",
        ));
    }
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| Failure::new("argument.json", error.to_string()))?;
    ValidateDocument("SessionCronRequest", &value).map_err(|error| Failure::new("argument.json", error))?;
    serde_json::from_value(value).map_err(|error| Failure::new("argument.json", error.to_string()))
}
pub use ArmillaryClient::ResponseIdentity::ValidateCronResponse as validateResponse;
pub fn format(value: &Value, locale: &Locale) -> Result<String> {
    Ok(crate::Views::Resources::crons(value, locale, None)?.unstyled())
}

pub async fn execute(
    client: &ClientPort,
    noun: &clap::ArgMatches,
    session: &str,
    scope: &str,
) -> Result<Value> {
    let (verb, arguments) = noun
        .subcommand()
        .ok_or_else(|| Failure::new("argument.command", "Cron operation required"))?;
    let session = session.to_owned();
    if matches!(verb, "create" | "retry" | "pending") {
        let submission = CronSubmission::open(&cronDirectory()?, scope, &session)?;
        if verb == "pending" {
            return Ok(json!({"pending":submission.pending()?}));
        }
        let pending = if verb == "retry" {
            submission
                .pending()?
                .ok_or_else(|| Failure::new("submission.empty", "No pending Cron submission"))?
        } else {
            let bytes = tokio::fs::read(arguments.get_one::<String>("file").expect("required"))
                .await
                .map_err(|error| Failure::new("argument.file", error.to_string()))?;
            submission.prepare(
                request(&bytes)?,
                arguments.get_one::<String>("key").cloned(),
            )?
        };
        return submission.submit(client, &pending).await;
    }
    let id = || arguments.get_one::<String>("id").expect("required").clone();
    let operation = match verb {
        "list" => CronCommand::List { session },
        "get" => CronCommand::Get { session, id: id() },
        "delete" => CronCommand::Delete { session, id: id() },
        "decide" => CronCommand::Decide {
            session,
            id: id(),
            action: arguments
                .get_one::<String>("action")
                .expect("required")
                .clone(),
        },
        "fires" => CronCommand::Fires {
            session,
            id: id(),
            before: arguments
                .get_one::<String>("before")
                .map(|cursor| cursor.parse())
                .transpose()
                .map_err(|_| Failure::new("argument.number", "Invalid cursor"))?,
        },
        _ => return Err(Failure::new("argument.command", "Unknown Cron operation")),
    };
    client.request(Command::Cron(operation)).await
}
/// A foreground local process owns its scheduled work after the initiating Run ends.
pub async fn foregroundWork(client: &ClientPort, session: &str) -> Result<bool> {
    if !client.isLocal() {
        return Ok(false);
    }
    let snapshot = client
        .request(Command::Session(SessionCommand::Snapshot(session.into())))
        .await?;
    if snapshot["session"]["state"] != "active" {
        return Ok(false);
    }
    if snapshot["runs"].as_array().is_some_and(|runs| {
        runs.iter().any(|run| {
            matches!(
                run["state"].as_str(),
                Some("queued" | "running" | "awaitingPermission")
            )
        })
    }) {
        return Ok(true);
    }
    if crate::Registry::Feature::SessionAgents.providedBy(&client.discover().await?) {
        let agents = client
            .request(Command::Agent(Box::new(crate::Ports::AgentCommand::List {
                session: session.into(),
            })))
            .await?;
        if agents["items"].as_array().is_some_and(|items| {
            items.iter().any(|agent| {
                matches!(
                    agent["execution"]["state"].as_str(),
                    Some("queued" | "running" | "waitingApproval" | "paused")
                )
            })
        }) {
            return Ok(true);
        }
    }
    let inputs = client
        .request(Command::Input(crate::Ports::InputCommand::List {
            session: session.into(),
        }))
        .await?;
    if inputs.get("blockedReason").is_some() {
        return Ok(false);
    }
    let list = client
        .request(Command::Cron(CronCommand::List {
            session: session.into(),
        }))
        .await?;
    if list["items"]
        .as_array()
        .is_some_and(|items| items.iter().any(|task| task["state"] == "scheduled"))
    {
        return Ok(true);
    }
    Ok(inputs["pending"]
        .as_array()
        .is_some_and(|items| items.iter().any(|input| input.get("source").is_some())))
}
