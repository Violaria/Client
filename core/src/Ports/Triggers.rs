use super::*;
use ArmillaryProtocol::*;

#[derive(Clone, Debug)]
pub enum TriggerCommand {
    List,
    Get(String),
    Publish(TriggerPublishRequest),
    Preview(TriggerPreviewRequest),
    State(String, TriggerStateRequest),
    Event(String, TriggerEventRequest),
    History(String, Option<u64>),
    Fire(String, String),
    Decide(String, String, TriggerFireDecision),
}
impl TriggerCommand {
    pub(super) async fn remote(self, client: &Transport::Client) -> Result<Value> {
        let trigger =
            |operation: Operation, id: &str| operation.endpoint(&[("triggerId", Identifier(id))]);
        let (endpoint, body, schema, identity) = match self {
            Self::List => (
                Operation::ListTriggers.endpoint(&[])?,
                None,
                "TriggerList",
                None,
            ),
            Self::Get(id) => (
                trigger(Operation::GetTrigger, &id)?,
                None,
                "TriggerView",
                Some(id),
            ),
            Self::Publish(request) => (
                Operation::PublishTrigger.endpoint(&[])?,
                Some(json!(request)),
                "TriggerView",
                Some(request.definition.id),
            ),
            Self::Preview(request) => (
                Operation::PreviewTrigger.endpoint(&[])?,
                Some(json!(request)),
                "TriggerPreview",
                None,
            ),
            Self::State(id, request) => (
                trigger(Operation::SetTriggerState, &id)?,
                Some(json!(request)),
                "TriggerView",
                Some(id),
            ),
            Self::Event(id, request) => (
                trigger(Operation::DeliverTriggerEvent, &id)?,
                Some(json!(request)),
                "TriggerFireView",
                Some(id),
            ),
            Self::History(id, before) => (
                trigger(Operation::TriggerHistory, &id)?.withOptional("before", before),
                None,
                "TriggerHistory",
                Some(id),
            ),
            Self::Fire(id, fire) => (
                Operation::TriggerFire.endpoint(&[
                    ("triggerId", Identifier(&id)),
                    ("fireId", Identifier(&fire)),
                ])?,
                None,
                "TriggerFireView",
                Some(id),
            ),
            Self::Decide(id, fire, request) => (
                Operation::DecideTriggerFire.endpoint(&[
                    ("triggerId", Identifier(&id)),
                    ("fireId", Identifier(&fire)),
                ])?,
                Some(json!(request)),
                "TriggerFireView",
                Some(id),
            ),
        };
        let value = client.json(&endpoint, body, None, None).await?;
        ValidateDocument(schema, &value).map_err(|error| Failure::new("protocol.invalid", error))?;
        if let Some(id) = identity {
            let valid = match schema {
                "TriggerView" => value["definition"]["id"] == id,
                "TriggerHistory" => value["items"]
                    .as_array()
                    .is_some_and(|items| items.iter().all(|item| item["triggerId"] == id)),
                _ => value["triggerId"] == id,
            };
            if !valid {
                return Err(Failure::new(
                    "protocol.identity",
                    "Trigger response belongs to another definition",
                ));
            }
        }
        Ok(value)
    }
}
