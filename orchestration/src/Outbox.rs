//! Keep the durable intent and its exclusive lease together until the receipt is checked.
use crate::Conversation;
use ArmillaryClientCore::{
    Ports::{ClientPort, Command, InputCommand},
    ResponseIdentity::ValidateInputResponse,
    SkillInput,
    Submission::{self, DurableSubmission, Pending, SubmissionRequest},
    Transport::{Failure, Result},
    Wire::Decode,
};
use ArmillaryProtocol::{
    InputPriority, InputState, RunRequest, RunState, SessionInput, SessionInputList,
    SessionInputRequest,
};
use serde_json::Value;

pub struct Prepared<R> {
    Journal: DurableSubmission<R>,
    Intent: Pending<R>,
}
impl<R: SubmissionRequest + Send + 'static> Prepared<R> {
    pub fn New(
        Journal: DurableSubmission<R>,
        Request: Option<R>,
        Key: Option<String>,
    ) -> Result<Self> {
        let Intent = match Request {
            Some(Request) => Journal.Prepare(Request, Key)?,
            None => Journal
                .Pending()?
                .ok_or_else(|| Failure::New("Submission.Empty", "No pending submission"))?,
        };
        Ok(Self { Journal, Intent })
    }
    pub fn Request(&self) -> &R {
        &self.Intent.Request
    }
    pub async fn Send(self, Client: &ClientPort) -> Result<Value> {
        self.Journal.SubmitOwned(Client, self.Intent).await
    }
}
impl Conversation {
    pub fn Message(&self, Input: String) -> Result<RunRequest> {
        let Attempt = self
            .Model()
            .Runs
            .last()
            .filter(|Run| Run.State == RunState::Interrupted)
            .map(|Run| Run.Id.clone());
        Submission::RunRequest(Input, Attempt, Some(self.Snapshot()))
    }
    pub fn Queue(
        &self,
        Input: String,
        Priority: InputPriority,
        WhenOnline: Option<bool>,
    ) -> Result<SessionInputRequest> {
        if Submission::BashScript(&Input).is_some() {
            return Err(Failure::New(
                "Session.Busy",
                "Submit Bash mode when the Session is idle",
            ));
        }
        let (Input, Skill) = SkillInput::Input(Input, Some(self.Snapshot()))?;
        Ok(SessionInputRequest {
            TimeZone: ArmillaryClientCore::Submission::ClientTimeZone(),
            CompactionWindow: None,
            WhenOnline,
            Input,
            Priority,
            Skill,
            Attachments: None,
        })
    }
    pub async fn Inputs(&self, Client: &ClientPort) -> Result<SessionInputList> {
        let Value = Client
            .Request(Command::Input(InputCommand::List {
                Session: self.SessionId().into(),
            }))
            .await?;
        Decode(&Value)
    }
    pub fn Withdraw(&self, Id: String) -> Command {
        Command::Input(InputCommand::Withdraw {
            Session: self.SessionId().into(),
            Id,
        })
    }
}
pub fn Withdrawn(Value: &Value, Session: &str, Id: &str) -> Result<SessionInputRequest> {
    ValidateInputResponse("SessionInput", Value, Session, Some(Id))?;
    let Item: SessionInput = Decode(Value)?;
    if Item.State != InputState::Withdrawn || Item.Source.is_some() {
        return Err(Failure::New(
            "Protocol.Invalid",
            "Withdrawal was not confirmed",
        ));
    }
    Ok(Item.Request)
}
