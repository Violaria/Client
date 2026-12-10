use super::*;
use ArmillaryProtocol::*;
#[derive(Clone, Debug)]
pub enum CronCommand {
    List {
        session: String,
    },
    Get {
        session: String,
        id: String,
    },
    Create {
        session: String,
        key: String,
        request: SessionCronRequest,
    },
    Delete {
        session: String,
        id: String,
    },
    Decide {
        session: String,
        id: String,
        action: String,
    },
    Fires {
        session: String,
        id: String,
        before: Option<u64>,
    },
}
impl CronCommand {
    pub(super) async fn remote(self, client: &Transport::Client) -> Result<Value> {
        let cron = |operation: Operation, session: &str, id: &str| {
            operation.endpoint(&[
                ("sessionId", Identifier(session)),
                ("cronId", Identifier(id)),
            ])
        };
        let (session, id, endpoint, body, key, schema) = match self {
            Self::List { session } => {
                let endpoint =
                    Operation::ListSessionCrons.endpoint(&[("sessionId", Identifier(&session))])?;
                (session, None, endpoint, None, None, "SessionCronList")
            }
            Self::Get { session, id } => {
                let endpoint = cron(Operation::GetSessionCron, &session, &id)?;
                (session, Some(id), endpoint, None, None, "SessionCronView")
            }
            Self::Create {
                session,
                key,
                request,
            } => {
                let endpoint = Operation::CreateSessionCron
                    .endpoint(&[("sessionId", Identifier(&session))])?;
                (
                    session,
                    None,
                    endpoint,
                    Some(json!(request)),
                    Some(key),
                    "SessionCronView",
                )
            }
            Self::Delete { session, id } => {
                let endpoint = cron(Operation::DeleteSessionCron, &session, &id)?;
                (session, Some(id), endpoint, None, None, "SessionCronView")
            }
            Self::Decide {
                session,
                id,
                action,
            } => {
                let endpoint = cron(Operation::DecideSessionCron, &session, &id)?;
                (
                    session,
                    Some(id),
                    endpoint,
                    Some(json!({"action":action})),
                    None,
                    "SessionCronView",
                )
            }
            Self::Fires {
                session,
                id,
                before,
            } => {
                let endpoint = cron(Operation::SessionCronHistory, &session, &id)?
                    .withOptional("before", before);
                (
                    session,
                    Some(id),
                    endpoint,
                    None,
                    None,
                    "SessionCronFirePage",
                )
            }
        };
        let value = client.json(&endpoint, body, key.as_deref(), None).await?;
        crate::ResponseIdentity::ValidateCronResponse(schema, &value, &session, id.as_deref())?;
        Ok(value)
    }
    #[cfg(feature = "embedded")]
    pub(super) async fn embedded(self, host: &ArmillaryHost::Host) -> ArmillaryHost::Result<Value> {
        Ok(match self {
            Self::List { session } => json!(host.crons(OWNER, &session).await?),
            Self::Get { session, id } => json!(host.cron(OWNER, &session, &id).await?),
            Self::Create {
                session,
                key,
                request,
            } => json!(host.createCron(OWNER, &session, &key, request).await?),
            Self::Delete { session, id } => json!(host.deleteCron(OWNER, &session, &id).await?),
            Self::Decide {
                session,
                id,
                action,
            } => json!(
                host.decideCron(OWNER, &session, &id, SessionCronDecision { action })
                    .await?
            ),
            Self::Fires {
                session,
                id,
                before,
            } => json!(host.cronFires(OWNER, &session, &id, before).await?),
        })
    }
}
