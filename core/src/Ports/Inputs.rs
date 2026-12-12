use super::*;
use ArmillaryProtocol::*;

#[derive(Clone, Debug)]
pub enum InputCommand {
    List {
        Session: String,
    },
    Get {
        Session: String,
        Id: String,
    },
    Enqueue {
        Session: String,
        Key: String,
        Request: SessionInputRequest,
    },
    Withdraw {
        Session: String,
        Id: String,
    },
}
impl InputCommand {
    pub(super) async fn Remote(self, Client: &Transport::Client) -> Result<Value> {
        let (Session, Id, Endpoint, Body, Key, Schema) = match self {
            Self::List { Session } => {
                let Endpoint = Operation::ListSessionInputs
                    .Endpoint(&[("SessionId", Identifier(&Session))])?;
                (Session, None, Endpoint, None, None, "SessionInputList")
            }
            Self::Get { Session, Id } => {
                let Endpoint = Operation::GetSessionInput.Endpoint(&[
                    ("SessionId", Identifier(&Session)),
                    ("InputId", Identifier(&Id)),
                ])?;
                (Session, Some(Id), Endpoint, None, None, "SessionInput")
            }
            Self::Enqueue {
                Session,
                Key,
                Request,
            } => {
                let Endpoint = Operation::EnqueueSessionInput
                    .Endpoint(&[("SessionId", Identifier(&Session))])?;
                (
                    Session,
                    None,
                    Endpoint,
                    Some(json!(Request)),
                    Some(Key),
                    "SessionInput",
                )
            }
            Self::Withdraw { Session, Id } => {
                let Endpoint = Operation::WithdrawSessionInput.Endpoint(&[
                    ("SessionId", Identifier(&Session)),
                    ("InputId", Identifier(&Id)),
                ])?;
                (Session, Some(Id), Endpoint, None, None, "SessionInput")
            }
        };
        let Value = Client.Json(&Endpoint, Body, Key.as_deref(), None).await?;
        crate::ResponseIdentity::ValidateInputResponse(Schema, &Value, &Session, Id.as_deref())?;
        Ok(Value)
    }
}
