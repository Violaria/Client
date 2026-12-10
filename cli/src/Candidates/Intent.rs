use super::*;
use crate::App::Submission::{DurableSubmission, SubmissionRequest, stateDirectory};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum CandidateMutation {
    Choose {
        attempt: String,
        decision: ModelCandidateDecision,
    },
    Recover {
        run: String,
        request: RunCandidateRecoveryRequest,
    },
}
pub type CandidateSubmission = DurableSubmission<CandidateMutation>;
pub fn directory() -> Result<std::path::PathBuf> {
    Ok(stateDirectory()?.join("candidates"))
}
impl CandidateMutation {
    pub fn operation(&self, session: String, key: String) -> CandidateCommand {
        match self {
            Self::Choose { attempt, decision } => CandidateCommand::Choose {
                session,
                attempt: attempt.clone(),
                decision: decision.clone(),
            },
            Self::Recover { run, request } => CandidateCommand::Recover {
                session,
                run: run.clone(),
                key,
                request: request.clone(),
            },
        }
    }
}
impl SubmissionRequest for CandidateMutation {
    const SCHEMA: &'static str = "CandidateMutation";
    const RECEIPT: &'static str = "ModelSelectionSummary";
    fn command(&self, session: String, key: String) -> Command {
        Command::Candidate(self.operation(session, key))
    }
    fn validateRequest(&self) -> Result<()> {
        let (id, schema, value) = match self {
            Self::Choose { attempt, decision } => {
                (attempt, "ModelCandidateDecision", json!(decision))
            }
            Self::Recover { run, request } => (run, "RunCandidateRecoveryRequest", json!(request)),
        };
        if id.len() > 512 {
            return Err(Failure::new(
                "argument.identifier",
                "Candidate identity is too long",
            ));
        }
        let attempt = match self {
            Self::Choose { attempt, .. } => attempt,
            Self::Recover { run, request } => {
                crate::Transport::segment(run)?;
                &request.attemptId
            }
        };
        for part in attempt.split(':') {
            crate::Transport::segment(part)?;
        }
        ValidateDocument(schema, &value).map_err(|error| Failure::new("argument.invalid", error))
    }
    fn customReceipt(&self, value: &Value, session: &str) -> Result<bool> {
        self.operation(session.into(), String::new())
            .ValidateResponse(
                if matches!(self, Self::Choose { .. }) {
                    "ModelSelectionSummary"
                } else {
                    "RunView"
                },
                value,
            )?;
        Ok(true)
    }
}
