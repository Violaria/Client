use super::*;
use ArmillaryProtocol::*;
#[derive(Clone, Debug)]
pub enum CronCommand {
    List {
        Session: String,
    },
    Get {
        Session: String,
        Id: String,
    },
    Create {
        Session: String,
        Key: String,
        Request: SessionCronRequest,
    },
    Delete {
        Session: String,
        Id: String,
    },
    Decide {
        Session: String,
        Id: String,
        Action: String,
    },
    Fires {
        Session: String,
        Id: String,
        Before: Option<u64>,
    },
}
impl CronCommand {
    pub(super) async fn Remote(self, Client: &Transport::Client) -> Result<Value> {
        let Cron = |Operation: Operation, Session: &str, Id: &str| {
            Operation.Endpoint(&[
                ("SessionId", Identifier(Session)),
                ("CronId", Identifier(Id)),
            ])
        };
        let (Session, Id, Endpoint, Body, Key, Schema) = match self {
            Self::List { Session } => {
                let Endpoint =
                    Operation::ListSessionCrons.Endpoint(&[("SessionId", Identifier(&Session))])?;
                (Session, None, Endpoint, None, None, "SessionCronList")
            }
            Self::Get { Session, Id } => {
                let Endpoint = Cron(Operation::GetSessionCron, &Session, &Id)?;
                (Session, Some(Id), Endpoint, None, None, "SessionCronView")
            }
            Self::Create {
                Session,
                Key,
                Request,
            } => {
                let Endpoint = Operation::CreateSessionCron
                    .Endpoint(&[("SessionId", Identifier(&Session))])?;
                (
                    Session,
                    None,
                    Endpoint,
                    Some(json!(Request)),
                    Some(Key),
                    "SessionCronView",
                )
            }
            Self::Delete { Session, Id } => {
                let Endpoint = Cron(Operation::DeleteSessionCron, &Session, &Id)?;
                (Session, Some(Id), Endpoint, None, None, "SessionCronView")
            }
            Self::Decide {
                Session,
                Id,
                Action,
            } => {
                let Endpoint = Cron(Operation::DecideSessionCron, &Session, &Id)?;
                (
                    Session,
                    Some(Id),
                    Endpoint,
                    Some(json!({"Action":Action})),
                    None,
                    "SessionCronView",
                )
            }
            Self::Fires {
                Session,
                Id,
                Before,
            } => {
                let Endpoint = Cron(Operation::SessionCronHistory, &Session, &Id)?
                    .WithOptional("Before", Before);
                (
                    Session,
                    Some(Id),
                    Endpoint,
                    None,
                    None,
                    "SessionCronFirePage",
                )
            }
        };
        let Value = Client.Json(&Endpoint, Body, Key.as_deref(), None).await?;
        crate::ResponseIdentity::ValidateCronResponse(Schema, &Value, &Session, Id.as_deref())?;
        Ok(Value)
    }
    #[cfg(feature = "embedded")]
    pub(super) async fn Embedded(self, Host: &ArmillaryHost::Host) -> ArmillaryHost::Result<Value> {
        Ok(match self {
            Self::List { Session } => json!(Host.Crons(LocalOwner, &Session).await?),
            Self::Get { Session, Id } => json!(Host.Cron(LocalOwner, &Session, &Id).await?),
            Self::Create {
                Session,
                Key,
                Request,
            } => json!(Host.CreateCron(LocalOwner, &Session, &Key, Request).await?),
            Self::Delete { Session, Id } => {
                json!(Host.DeleteCron(LocalOwner, &Session, &Id).await?)
            }
            Self::Decide {
                Session,
                Id,
                Action,
            } => json!(
                Host.DecideCron(LocalOwner, &Session, &Id, SessionCronDecision { Action })
                    .await?
            ),
            Self::Fires {
                Session,
                Id,
                Before,
            } => json!(Host.CronFires(LocalOwner, &Session, &Id, Before).await?),
        })
    }
}
