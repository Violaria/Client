use super::*;
use ArmillaryProtocol::{SessionBranchReceipt, SessionBranchRequest, SessionHistoryPage};

impl App {
    pub(super) fn forkSession(&mut self, prompt: String) -> Result<()> {
        let parent = self.selectedSession()?;
        let client = self.client.clone();
        self.jobs.spawn(async move {
            Reply {
                request: Request::Fork,
                result: fork(&client, parent, prompt).await,
            }
        });
        Ok(())
    }
}

async fn fork(client: &ClientPort, parent: String, prompt: String) -> Result<Value> {
    let request = if prompt.is_empty() {
        None
    } else {
        Some(crate::App::Submission::runRequest(prompt, None, None)?)
    };
    let history = client
        .request(Command::Session(SessionCommand::History {
            session: parent.clone(),
            before: None,
            text: None,
        }))
        .await?;
    let page: SessionHistoryPage = crate::Wire::decode(&history)?;
    if page.sessionId != parent {
        return Err(Failure::new(
            "protocol.identity",
            "Unexpected session history",
        ));
    }
    let latest = page
        .items
        .first()
        .ok_or_else(|| Failure::new("argument.session", "No conversation messages to fork"))?;
    let value = client
        .request(Command::Session(SessionCommand::Branch {
            session: parent.clone(),
            key: uuid::Uuid::new_v4().to_string(),
            request: SessionBranchRequest {
                throughMessageId: latest.messageId.clone(),
            },
        }))
        .await?;
    let receipt: SessionBranchReceipt = crate::Wire::decode(&value)?;
    if receipt.lineage.parentSessionId != parent
        || receipt.lineage.throughMessageId != latest.messageId
        || receipt.session.id == parent
    {
        return Err(Failure::new("protocol.identity", "Unexpected fork receipt"));
    }
    let id = receipt.session.id;
    if let Some(request) = request
        && let Err(error) = client
            .request(Command::Session(SessionCommand::Start {
                session: id.clone(),
                key: uuid::Uuid::new_v4().to_string(),
                request: Box::new(request),
            }))
            .await
    {
        return Ok(json!({"session":id,"promptError":error.code}));
    }
    Ok(json!({"session":id}))
}
