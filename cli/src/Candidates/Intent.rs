use super::*;
use crate::App::Submission::{DurableSubmission, StateDirectory, SubmissionRequest};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "Kind",
    deny_unknown_fields
)]
pub enum CandidateMutation {
    Choose {
        Attempt: String,
        Decision: ModelCandidateDecision,
    },
    Recover {
        Run: String,
        Request: RunCandidateRecoveryRequest,
    },
}
pub type CandidateSubmission = DurableSubmission<CandidateMutation>;
pub fn Directory() -> Result<std::path::PathBuf> {
    Ok(StateDirectory()?.join("candidates"))
}
impl CandidateMutation {
    pub fn Operation(&self, Session: String, Key: String) -> CandidateCommand {
        match self {
            Self::Choose { Attempt, Decision } => CandidateCommand::Choose {
                Session,
                Attempt: Attempt.clone(),
                Decision: Decision.clone(),
            },
            Self::Recover { Run, Request } => CandidateCommand::Recover {
                Session,
                Run: Run.clone(),
                Key,
                Request: Request.clone(),
            },
        }
    }
}
impl SubmissionRequest for CandidateMutation {
    const Schema: &'static str = "CandidateMutation";
    const Receipt: &'static str = "ModelSelectionSummary";
    fn Command(&self, Session: String, Key: String) -> Command {
        Command::Candidate(self.Operation(Session, Key))
    }
    fn ValidateRequest(&self) -> Result<()> {
        let (Id, Schema, Value) = match self {
            Self::Choose { Attempt, Decision } => {
                (Attempt, "ModelCandidateDecision", json!(Decision))
            }
            Self::Recover { Run, Request } => (Run, "RunCandidateRecoveryRequest", json!(Request)),
        };
        if Id.len() > 512 {
            return Err(Failure::New(
                "Argument.Identifier",
                "Candidate identity is too long",
            ));
        }
        let Attempt = match self {
            Self::Choose { Attempt, .. } => Attempt,
            Self::Recover { Run, Request } => {
                crate::Transport::Segment(Run)?;
                &Request.AttemptId
            }
        };
        for Part in Attempt.split(':') {
            crate::Transport::Segment(Part)?;
        }
        ValidateDocument(Schema, &Value).map_err(|Error| Failure::New("Argument.Invalid", Error))
    }
    fn CustomReceipt(&self, Value: &Value, Session: &str) -> Result<bool> {
        self.Operation(Session.into(), String::new())
            .ValidateResponse(
                if matches!(self, Self::Choose { .. }) {
                    "ModelSelectionSummary"
                } else {
                    "RunView"
                },
                Value,
            )?;
        Ok(true)
    }
}
