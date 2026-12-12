//! Identity and preview shown to the person deciding a Session approval.
use crate::{
    Ports::{Command, SessionCommand},
    Transport::Result,
    Wire,
};
use serde_json::Value;

pub struct Approval {
    Id: String,
    PreviewDigest: Option<String>,
}
impl Approval {
    pub fn Presented(Shown: &ArmillaryProtocol::ApprovalView) -> Self {
        Self {
            Id: Shown.Id.clone(),
            PreviewDigest: Shown
                .Preview
                .as_ref()
                .map(|Preview| Preview.Digest().into()),
        }
    }
    pub fn FromView(Shown: &Value) -> Result<Self> {
        let PreviewDigest = match Shown.get("Preview") {
            None | Some(Value::Null) => None,
            Some(Preview) => Some(Wire::Text(Preview, "Digest")?.to_owned()),
        };
        Ok(Self {
            Id: Wire::Text(Shown, "Id")?.to_owned(),
            PreviewDigest,
        })
    }
    pub fn Decide(
        self,
        Decision: &str,
        Remember: Option<String>,
        Answers: Option<Vec<String>>,
    ) -> Command {
        Command::Session(SessionCommand::Approve {
            Approval: self.Id,
            PreviewDigest: self.PreviewDigest,
            Decision: Decision.into(),
            Remember,
            Answers,
        })
    }
}
