use super::*;
use ArmillaryProtocol::{SessionBranchReceipt, SessionBranchRequest, SessionHistoryPage};

impl App {
    pub(super) fn ForkSession(&mut self, Prompt: String) -> Result<()> {
        let Parent = self.SelectedSession()?;
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            Reply {
                Request: Request::Fork,
                Result: Fork(&Client, Parent, Prompt).await,
            }
        });
        Ok(())
    }
}

async fn Fork(Client: &ClientPort, Parent: String, Prompt: String) -> Result<Value> {
    let Request = if Prompt.is_empty() {
        None
    } else {
        Some(crate::App::Submission::RunRequest(Prompt, None, None)?)
    };
    let History = Client
        .Request(Command::Session(SessionCommand::History {
            Session: Parent.clone(),
            Before: None,
            Text: None,
        }))
        .await?;
    let Page: SessionHistoryPage = crate::Wire::Decode(&History)?;
    if Page.SessionId != Parent {
        return Err(Failure::New(
            "Protocol.Identity",
            "Unexpected session history",
        ));
    }
    let Latest = Page
        .Items
        .first()
        .ok_or_else(|| Failure::New("Argument.Session", "No conversation messages to fork"))?;
    let Value = Client
        .Request(Command::Session(SessionCommand::Branch {
            Session: Parent.clone(),
            Key: uuid::Uuid::new_v4().to_string(),
            Request: SessionBranchRequest {
                ThroughMessageId: Latest.MessageId.clone(),
            },
        }))
        .await?;
    let Receipt: SessionBranchReceipt = crate::Wire::Decode(&Value)?;
    if Receipt.Lineage.ParentSessionId != Parent
        || Receipt.Lineage.ThroughMessageId != Latest.MessageId
        || Receipt.Session.Id == Parent
    {
        return Err(Failure::New("Protocol.Identity", "Unexpected fork receipt"));
    }
    let Id = Receipt.Session.Id;
    if let Some(Request) = Request
        && let Err(Error) = Client
            .Request(Command::Session(SessionCommand::Start {
                Session: Id.clone(),
                Key: uuid::Uuid::new_v4().to_string(),
                Request: Box::new(Request),
            }))
            .await
    {
        return Ok(json!({"Session":Id,"PromptError":Error.Code}));
    }
    Ok(json!({"Session":Id}))
}
