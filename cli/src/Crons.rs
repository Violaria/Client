use crate::App::Submission::{CronDirectory, CronSubmission};
use crate::{
    Locale,
    Ports::{ClientPort, Command, CronCommand},
    Transport::{Failure, Result},
};
use ArmillaryProtocol::{SessionCronRequest, ValidateDocument};
use serde_json::{Value, json};
pub fn Request(Bytes: &[u8]) -> Result<SessionCronRequest> {
    if Bytes.len() > 131072 {
        return Err(Failure::New(
            "Argument.File",
            "Cron request exceeds 128 KiB",
        ));
    }
    let Value: Value = serde_json::from_slice(Bytes)
        .map_err(|Error| Failure::New("Argument.Json", Error.to_string()))?;
    ValidateDocument("SessionCronRequest", &Value)
        .map_err(|Error| Failure::New("Argument.Json", Error))?;
    serde_json::from_value(Value).map_err(|Error| Failure::New("Argument.Json", Error.to_string()))
}
pub use ArmillaryClientCore::ResponseIdentity::ValidateCronResponse as ValidateResponse;
pub fn Format(Value: &Value, Locale: &Locale) -> Result<String> {
    Ok(crate::Views::Resources::Crons(Value, Locale, None)?.Unstyled())
}

pub async fn Execute(
    Client: &ClientPort,
    Noun: &clap::ArgMatches,
    Session: &str,
    Scope: &str,
) -> Result<Value> {
    let (Verb, Arguments) = Noun
        .subcommand()
        .ok_or_else(|| Failure::New("Argument.Command", "Cron operation required"))?;
    let Session = Session.to_owned();
    if matches!(Verb, "Create" | "Retry" | "Pending") {
        let Submission = CronSubmission::Open(&CronDirectory()?, Scope, &Session)?;
        if Verb == "Pending" {
            return Ok(json!({"Pending":Submission.Pending()?}));
        }
        let Pending = if Verb == "Retry" {
            Submission
                .Pending()?
                .ok_or_else(|| Failure::New("Submission.Empty", "No pending Cron submission"))?
        } else {
            let Bytes = tokio::fs::read(Arguments.get_one::<String>("File").expect("required"))
                .await
                .map_err(|Error| Failure::New("Argument.File", Error.to_string()))?;
            Submission.Prepare(
                Request(&Bytes)?,
                Arguments.get_one::<String>("Key").cloned(),
            )?
        };
        return Submission.Submit(Client, &Pending).await;
    }
    let Id = || Arguments.get_one::<String>("Id").expect("required").clone();
    let Operation = match Verb {
        "List" => CronCommand::List { Session },
        "Get" => CronCommand::Get { Session, Id: Id() },
        "Delete" => CronCommand::Delete { Session, Id: Id() },
        "Decide" => CronCommand::Decide {
            Session,
            Id: Id(),
            Action: Arguments
                .get_one::<String>("Action")
                .expect("required")
                .clone(),
        },
        "Fires" => CronCommand::Fires {
            Session,
            Id: Id(),
            Before: Arguments
                .get_one::<String>("Before")
                .map(|Cursor| Cursor.parse())
                .transpose()
                .map_err(|_| Failure::New("Argument.Number", "Invalid cursor"))?,
        },
        _ => return Err(Failure::New("Argument.Command", "Unknown Cron operation")),
    };
    Client.Request(Command::Cron(Operation)).await
}
