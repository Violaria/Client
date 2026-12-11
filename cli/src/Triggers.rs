use crate::{
    Ports::{ClientPort, Command, TriggerCommand},
    Transport::{Failure, Result},
};
use clap::ArgMatches;
use serde::de::DeserializeOwned;
use serde_json::Value;

fn Value<'a>(Arguments: &'a ArgMatches, Key: &str) -> Result<&'a str> {
    Arguments
        .get_one::<String>(Key)
        .map(String::as_str)
        .ok_or_else(|| Failure::New("Argument.Missing", Key))
}
async fn Request<T: DeserializeOwned>(Arguments: &ArgMatches, Schema: &str) -> Result<T> {
    let Bytes = tokio::fs::read(Value(Arguments, "File")?)
        .await
        .map_err(|Error| Failure::New("Argument.File", Error.to_string()))?;
    if Bytes.len() > 65536 {
        return Err(Failure::New(
            "Argument.File",
            "Trigger request exceeds 64 KiB",
        ));
    }
    let Body: Value = serde_json::from_slice(&Bytes)
        .map_err(|Error| Failure::New("Argument.Json", Error.to_string()))?;
    ArmillaryProtocol::ValidateDocument(Schema, &Body)
        .map_err(|Error| Failure::New("Argument.Json", Error))?;
    serde_json::from_value(Body).map_err(|Error| Failure::New("Argument.Json", Error.to_string()))
}
pub async fn Execute(Client: &ClientPort, Noun: &ArgMatches) -> Result<Value> {
    let (Verb, Arguments) = Noun
        .subcommand()
        .ok_or_else(|| Failure::New("Argument.Command", "Trigger operation is required"))?;
    let Operation = match Verb {
        "List" => TriggerCommand::List,
        "Get" => TriggerCommand::Get(Value(Arguments, "Id")?.into()),
        "Publish" => TriggerCommand::Publish(Request(Arguments, "TriggerPublishRequest").await?),
        "Preview" => TriggerCommand::Preview(Request(Arguments, "TriggerPreviewRequest").await?),
        "State" => TriggerCommand::State(
            Value(Arguments, "Id")?.into(),
            Request(Arguments, "TriggerStateRequest").await?,
        ),
        "Event" => TriggerCommand::Event(
            Value(Arguments, "Id")?.into(),
            Request(Arguments, "TriggerEventRequest").await?,
        ),
        "History" => TriggerCommand::History(
            Value(Arguments, "Id")?.into(),
            Arguments
                .get_one::<String>("Before")
                .map(|Before| {
                    Before
                        .parse::<u64>()
                        .map_err(|_| Failure::New("Argument.Number", "Before"))
                })
                .transpose()?,
        ),
        "Fire" => TriggerCommand::Fire(
            Value(Arguments, "Id")?.into(),
            Value(Arguments, "Fire")?.into(),
        ),
        "Decide" => TriggerCommand::Decide(
            Value(Arguments, "Id")?.into(),
            Value(Arguments, "Fire")?.into(),
            Request(Arguments, "TriggerFireDecision").await?,
        ),
        _ => {
            return Err(Failure::New(
                "Argument.Command",
                "Unknown trigger operation",
            ));
        }
    };
    Client.Request(Command::Trigger(Box::new(Operation))).await
}
