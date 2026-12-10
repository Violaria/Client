use super::*;
use ArmillaryProtocol::*;

#[derive(Clone, Debug)]
pub enum InputCommand {
    List {
        session: String,
    },
    Get {
        session: String,
        id: String,
    },
    Enqueue {
        session: String,
        key: String,
        request: SessionInputRequest,
    },
    Withdraw {
        session: String,
        id: String,
    },
}
impl InputCommand {
    pub(super) async fn remote(self, client: &Transport::Client) -> Result<Value> {
        let (session, id, endpoint, body, key, schema) = match self {
            Self::List { session } => {
                let endpoint = Operation::ListSessionInputs
                    .endpoint(&[("sessionId", Identifier(&session))])?;
                (session, None, endpoint, None, None, "SessionInputList")
            }
            Self::Get { session, id } => {
                let endpoint = Operation::GetSessionInput.endpoint(&[
                    ("sessionId", Identifier(&session)),
                    ("inputId", Identifier(&id)),
                ])?;
                (session, Some(id), endpoint, None, None, "SessionInput")
            }
            Self::Enqueue {
                session,
                key,
                request,
            } => {
                let endpoint = Operation::EnqueueSessionInput
                    .endpoint(&[("sessionId", Identifier(&session))])?;
                (
                    session,
                    None,
                    endpoint,
                    Some(json!(request)),
                    Some(key),
                    "SessionInput",
                )
            }
            Self::Withdraw { session, id } => {
                let endpoint = Operation::WithdrawSessionInput.endpoint(&[
                    ("sessionId", Identifier(&session)),
                    ("inputId", Identifier(&id)),
                ])?;
                (session, Some(id), endpoint, None, None, "SessionInput")
            }
        };
        let value = client.json(&endpoint, body, key.as_deref(), None).await?;
        crate::ResponseIdentity::ValidateInputResponse(schema, &value, &session, id.as_deref())?;
        Ok(value)
    }
    #[cfg(feature = "embedded")]
    pub(super) async fn embedded(self, host: &ArmillaryHost::Host) -> ArmillaryHost::Result<Value> {
        Ok(match self {
            Self::List { session } => json!(host.inputs(OWNER, &session).await?),
            Self::Get { session, id } => json!(host.input(OWNER, &session, &id).await?),
            Self::Enqueue {
                session,
                key,
                request,
            } => json!(host.enqueueInput(OWNER, &session, &key, request).await?),
            Self::Withdraw { session, id } => {
                json!(host.withdrawInput(OWNER, &session, &id).await?)
            }
        })
    }
}
