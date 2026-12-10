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
    pub fn FromView(Shown: &Value) -> Result<Self> {
        let PreviewDigest = match Shown.get("preview") {
            None | Some(Value::Null) => None,
            Some(Preview) => Some(Wire::text(Preview, "digest")?.to_owned()),
        };
        Ok(Self {
            Id: Wire::text(Shown, "id")?.to_owned(),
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
            approval: self.Id,
            previewDigest: self.PreviewDigest,
            decision: Decision.into(),
            remember: Remember,
            answers: Answers,
        })
    }
}
