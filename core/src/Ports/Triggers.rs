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
    pub(super) async fn Remote(self, Client: &Transport::Client) -> Result<Value> {
        let Trigger =
            |Operation: Operation, Id: &str| Operation.Endpoint(&[("TriggerId", Identifier(Id))]);
        let (Endpoint, Body, Schema, Identity) = match self {
            Self::List => (
                Operation::ListTriggers.Endpoint(&[])?,
                None,
                "TriggerList",
                None,
            ),
            Self::Get(Id) => (
                Trigger(Operation::GetTrigger, &Id)?,
                None,
                "TriggerView",
                Some(Id),
            ),
            Self::Publish(Request) => (
                Operation::PublishTrigger.Endpoint(&[])?,
                Some(json!(Request)),
                "TriggerView",
                Some(Request.Definition.Id),
            ),
            Self::Preview(Request) => (
                Operation::PreviewTrigger.Endpoint(&[])?,
                Some(json!(Request)),
                "TriggerPreview",
                None,
            ),
            Self::State(Id, Request) => (
                Trigger(Operation::SetTriggerState, &Id)?,
                Some(json!(Request)),
                "TriggerView",
                Some(Id),
            ),
            Self::Event(Id, Request) => (
                Trigger(Operation::DeliverTriggerEvent, &Id)?,
                Some(json!(Request)),
                "TriggerFireView",
                Some(Id),
            ),
            Self::History(Id, Before) => (
                Trigger(Operation::TriggerHistory, &Id)?.WithOptional("Before", Before),
                None,
                "TriggerHistory",
                Some(Id),
            ),
            Self::Fire(Id, Fire) => (
                Operation::TriggerFire.Endpoint(&[
                    ("TriggerId", Identifier(&Id)),
                    ("FireId", Identifier(&Fire)),
                ])?,
                None,
                "TriggerFireView",
                Some(Id),
            ),
            Self::Decide(Id, Fire, Request) => (
                Operation::DecideTriggerFire.Endpoint(&[
                    ("TriggerId", Identifier(&Id)),
                    ("FireId", Identifier(&Fire)),
                ])?,
                Some(json!(Request)),
                "TriggerFireView",
                Some(Id),
            ),
        };
        let Value = Client.Json(&Endpoint, Body, None, None).await?;
        ValidateDocument(Schema, &Value)
            .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
        if let Some(Id) = Identity {
            let Valid = match Schema {
                "TriggerView" => Value["Definition"]["Id"] == Id,
                "TriggerHistory" => Value["Items"]
                    .as_array()
                    .is_some_and(|Items| Items.iter().all(|Item| Item["TriggerId"] == Id)),
                _ => Value["TriggerId"] == Id,
            };
            if !Valid {
                return Err(Failure::New(
                    "Protocol.Identity",
                    "Trigger response belongs to another definition",
                ));
            }
        }
        Ok(Value)
    }
}
