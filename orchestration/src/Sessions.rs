//! Session selection, observation and decisions shared by clients.
use ArmillaryClientCore::{
    Observation::{Observer, Update},
    Ports::{ClientPort, Command, SessionCommand},
    PresentedApproval::Approval,
    SessionProjection::SessionState,
    Transport::{Failure, Result},
    Wire::Decode,
};
use ArmillaryProtocol::{
    ApprovalView, SessionBranchReceipt, SessionBranchRequest, SessionCreate, SessionHistoryPage,
};
use serde_json::{Value, json};

pub enum Notice {
    Reconnecting,
    Resynchronized,
    Decision { Id: String, Status: String },
}

pub struct Conversation(SessionState);
impl std::ops::Deref for Conversation {
    type Target = SessionState;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl Conversation {
    pub fn FromSnapshot(Snapshot: Value, Session: &str) -> Result<(Self, u64)> {
        let (State, Cursor) = SessionState::FromSnapshot(Snapshot, Session)?;
        Ok((Self(State), Cursor))
    }
    pub async fn Open(Client: &ClientPort, Session: &str) -> Result<Self> {
        let Value = Client
            .Request(Command::Session(SessionCommand::Snapshot(Session.into())))
            .await?;
        Ok(Self::FromSnapshot(Value, Session)?.0)
    }
    pub async fn Switch(&mut self, Client: &ClientPort, Session: &str) -> Result<Observer> {
        let Next = Self::Open(Client, Session).await?;
        *self = Next;
        Ok(self.Follow(Client))
    }
    pub fn Follow(&self, Client: &ClientPort) -> Observer {
        Observer::New(Client.clone(), self.SessionId(), self.Cursor())
    }
    pub fn ReplaceInputs(&mut self, Value: &Value) -> Result<()> {
        self.0.ReplaceInputs(Value)
    }
    pub fn ReplaceSnapshot(&mut self, Snapshot: Value) -> Result<Vec<Notice>> {
        let (Next, Cursor) = Self::FromSnapshot(Snapshot, self.SessionId())?;
        if Cursor < self.Cursor() {
            return Err(Failure::New(
                "Protocol.Identity",
                "Session cursor regressed",
            ));
        }
        let mut Notices = vec![Notice::Resynchronized];
        for Old in self.Model().Pending() {
            if let Some(Recorded) = Next
                .Model()
                .Approvals
                .iter()
                .find(|Item| Item.Id == Old.Id && Item.Status != "Pending")
            {
                Notices.push(Notice::Decision {
                    Id: Recorded.Id.clone(),
                    Status: Recorded.Status.clone(),
                });
            }
        }
        *self = Next;
        Ok(Notices)
    }
    pub fn Apply(&mut self, Update: Update) -> Result<Vec<Notice>> {
        match Update {
            Update::Reconnecting => Ok(vec![Notice::Reconnecting]),
            Update::Snapshot(Value) => self.ReplaceSnapshot(Value),
            Update::Event(Event) => {
                let Decided = Event.Type == "Approval.Decided";
                let Id = if Decided {
                    Event.Payload["Id"].as_str().map(str::to_owned)
                } else {
                    None
                };
                if self.0.ApplyEvent(*Event)?
                    && let Some(Id) = Id
                    && let Some(Item) = self.Model().Approvals.iter().find(|Item| Item.Id == Id)
                {
                    return Ok(vec![Notice::Decision {
                        Id,
                        Status: Item.Status.clone(),
                    }]);
                }
                Ok(Vec::new())
            }
        }
    }
    pub fn Answer(
        &self,
        Shown: &ApprovalView,
        Decision: &str,
        Remember: Option<String>,
        Answers: Option<Vec<String>>,
    ) -> Result<Command> {
        if !self.Model().Pending().any(|Item| Item == Shown) {
            return Err(Failure::New(
                "Approval.Stale",
                "The displayed approval is no longer pending",
            ));
        }
        Ok(Approval::Presented(Shown).Decide(Decision, Remember, Answers))
    }
}
pub fn Create(Request: SessionCreate) -> Command {
    Command::Session(SessionCommand::Create(Request))
}
pub fn Lifecycle(Session: String, Action: String) -> Command {
    Command::Session(SessionCommand::Lifecycle { Session, Action })
}
/// Archives, restores or deletes a Session.
pub fn File(Session: String, Action: &str) -> Command {
    Command::Session(SessionCommand::File {
        Session,
        Action: Action.into(),
    })
}
/// Deletes a Session for good. An open Session is closed first, which ends
/// its work; closing an anonymous Session deletes it.
pub async fn Delete(Client: &ClientPort, Session: String) -> Result<Value> {
    let Snapshot = Client
        .Request(Command::Session(SessionCommand::Snapshot(Session.clone())))
        .await?;
    let mut State = Snapshot["Session"]["State"].clone();
    if State != "Closed" {
        if State != "Closing" {
            let View = Client
                .Request(Lifecycle(Session.clone(), "Close".into()))
                .await?;
            State = View["State"].clone();
        }
        if Snapshot["Session"]["Anonymous"] == true {
            return Ok(json!({ "Session": Session }));
        }
        let Deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while State == "Closing" && std::time::Instant::now() < Deadline {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            State = Client
                .Request(Command::Session(SessionCommand::Snapshot(Session.clone())))
                .await?["Session"]["State"]
                .clone();
        }
    }
    Client.Request(File(Session.clone(), "Delete")).await?;
    Ok(json!({ "Session": Session }))
}
pub async fn Fork(Client: &ClientPort, Parent: String, Prompt: String) -> Result<Value> {
    let Request = if Prompt.is_empty() {
        None
    } else {
        Some(ArmillaryClientCore::Submission::RunRequest(
            Prompt, None, None,
        )?)
    };
    let History = Client
        .Request(Command::Session(SessionCommand::History {
            Session: Parent.clone(),
            Before: None,
            Text: None,
        }))
        .await?;
    let Page: SessionHistoryPage = Decode(&History)?;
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
    let Receipt = Branch(
        Client,
        &Parent,
        &Latest.MessageId,
        uuid::Uuid::new_v4().to_string(),
    )
    .await?;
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

/// An activity page can be opened independently of a followed session.
pub fn DecideShown(
    Current: Option<&Conversation>,
    Shown: &Value,
    Decision: &str,
    Remember: Option<String>,
) -> Result<Command> {
    if let Some(Current) = Current {
        return Current.Answer(&Decode(Shown)?, Decision, Remember, None);
    }
    if Shown["Status"] != "Pending" {
        return Err(Failure::New(
            "Approval.Stale",
            "The approval has been answered",
        ));
    }
    Ok(Approval::FromView(Shown)?.Decide(Decision, Remember, None))
}
pub async fn Branch(
    Client: &ClientPort,
    Parent: &str,
    Through: &str,
    Key: String,
) -> Result<SessionBranchReceipt> {
    let Value = Client
        .Request(Command::Session(SessionCommand::Branch {
            Session: Parent.into(),
            Key,
            Request: SessionBranchRequest {
                ThroughMessageId: Through.into(),
            },
        }))
        .await?;
    ArmillaryProtocol::ValidateDocument("SessionBranchReceipt", &Value)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    let Receipt: SessionBranchReceipt = Decode(&Value)?;
    if Receipt.Lineage.ParentSessionId != Parent
        || Receipt.Lineage.ThroughMessageId != Through
        || Receipt.Session.Id == Parent
    {
        return Err(Failure::New("Protocol.Identity", "Unexpected fork receipt"));
    }
    Ok(Receipt)
}
