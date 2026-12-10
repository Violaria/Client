use crate::{
    Ports::{ClientPort, Command, TriggerCommand},
    Transport::{Failure, Result},
};
use clap::ArgMatches;
use serde::de::DeserializeOwned;
use serde_json::Value;

fn value<'a>(arguments: &'a ArgMatches, key: &str) -> Result<&'a str> {
    arguments
        .get_one::<String>(key)
        .map(String::as_str)
        .ok_or_else(|| Failure::new("argument.missing", key))
}
async fn request<T: DeserializeOwned>(arguments: &ArgMatches, schema: &str) -> Result<T> {
    let bytes = tokio::fs::read(value(arguments, "file")?)
        .await
        .map_err(|error| Failure::new("argument.file", error.to_string()))?;
    if bytes.len() > 65536 {
        return Err(Failure::new(
            "argument.file",
            "Trigger request exceeds 64 KiB",
        ));
    }
    let body: Value = serde_json::from_slice(&bytes)
        .map_err(|error| Failure::new("argument.json", error.to_string()))?;
    ArmillaryProtocol::ValidateDocument(schema, &body)
        .map_err(|error| Failure::new("argument.json", error))?;
    serde_json::from_value(body).map_err(|error| Failure::new("argument.json", error.to_string()))
}
pub async fn execute(client: &ClientPort, noun: &ArgMatches) -> Result<Value> {
    let (verb, arguments) = noun
        .subcommand()
        .ok_or_else(|| Failure::new("argument.command", "Trigger operation is required"))?;
    let operation = match verb {
        "list" => TriggerCommand::List,
        "get" => TriggerCommand::Get(value(arguments, "id")?.into()),
        "publish" => TriggerCommand::Publish(request(arguments, "TriggerPublishRequest").await?),
        "preview" => TriggerCommand::Preview(request(arguments, "TriggerPreviewRequest").await?),
        "state" => TriggerCommand::State(
            value(arguments, "id")?.into(),
            request(arguments, "TriggerStateRequest").await?,
        ),
        "event" => TriggerCommand::Event(
            value(arguments, "id")?.into(),
            request(arguments, "TriggerEventRequest").await?,
        ),
        "history" => TriggerCommand::History(
            value(arguments, "id")?.into(),
            arguments
                .get_one::<String>("before")
                .map(|before| {
                    before
                        .parse::<u64>()
                        .map_err(|_| Failure::new("argument.number", "before"))
                })
                .transpose()?,
        ),
        "fire" => TriggerCommand::Fire(
            value(arguments, "id")?.into(),
            value(arguments, "fire")?.into(),
        ),
        "decide" => TriggerCommand::Decide(
            value(arguments, "id")?.into(),
            value(arguments, "fire")?.into(),
            request(arguments, "TriggerFireDecision").await?,
        ),
        _ => {
            return Err(Failure::new(
                "argument.command",
                "Unknown trigger operation",
            ));
        }
    };
    client.request(Command::Trigger(Box::new(operation))).await
}
