mod Intent;
mod Terminal;
use crate::{
    Locale,
    Ports::{CandidateCommand, ClientPort, Command},
    Transport::{Failure, Result},
};
use ArmillaryProtocol::{ModelCandidateDecision, RunCandidateRecoveryRequest, ValidateDocument};
pub use Intent::{CandidateMutation, CandidateSubmission, Directory};
pub use Terminal::{ParseTerminalAction, TerminalAction, TerminalFormat};
use serde_json::{Value, json};

pub fn Parse(Matches: &clap::ArgMatches, Session: &str) -> Result<CandidateCommand> {
    let (Verb, Arguments) = Matches
        .subcommand()
        .ok_or_else(|| Failure::New("Argument.Command", "Candidate command required"))?;
    let Value = |Key: &str| {
        Arguments
            .get_one::<String>(Key)
            .cloned()
            .ok_or_else(|| Failure::New("Argument.Required", format!("Missing {Key}")))
    };
    let Session = Session.to_owned();
    Ok(match Verb {
        "List" => CandidateCommand::List {
            Session,
            After: Value("After")?
                .parse::<u64>()
                .ok()
                .filter(|Cursor| *Cursor <= 9_007_199_254_740_991)
                .ok_or_else(|| Failure::New("Argument.Number", "Invalid selection cursor"))?,
        },
        "Get" => CandidateCommand::Get {
            Session,
            Attempt: Value("Attempt")?,
        },
        "Choose" => {
            let Decision = ModelCandidateDecision {
                ResultDigest: Value("Digest")?,
                CandidateId: Value("Candidate")?,
            };
            ValidateDocument("ModelCandidateDecision", &json!(Decision))
                .map_err(|Error| Failure::New("Argument.Invalid", Error))?;
            CandidateCommand::Choose {
                Session,
                Attempt: Value("Attempt")?,
                Decision,
            }
        }
        "Recover" => {
            let Request = RunCandidateRecoveryRequest {
                AttemptId: Value("Attempt")?,
                ResultDigest: Value("Digest")?,
            };
            ValidateDocument("RunCandidateRecoveryRequest", &json!(Request))
                .map_err(|Error| Failure::New("Argument.Invalid", Error))?;
            let Key = Value("Key")?;
            if Key.is_empty() || Key.len() > 128 {
                return Err(Failure::New(
                    "Argument.Invalid",
                    "Recovery key must contain 1..128 bytes",
                ));
            }
            CandidateCommand::Recover {
                Session,
                Run: Value("Run")?,
                Key,
                Request,
            }
        }
        _ => {
            return Err(Failure::New(
                "Argument.Command",
                "Unknown candidate command",
            ));
        }
    })
}
pub async fn Execute(Client: &ClientPort, Noun: &clap::ArgMatches, Session: &str) -> Result<Value> {
    let Operation = Parse(Noun, Session)?;
    if Client.IsLocal()
        && matches!(
            Operation,
            CandidateCommand::Choose { .. } | CandidateCommand::Recover { .. }
        )
    {
        return Err(Failure::New(
            "Candidate.LocalInteractiveRequired",
            "Use the persistent TUI for local candidate mutations; one-shot commands close the Host",
        ));
    }
    Client.Request(Command::Candidate(Operation)).await
}
pub fn Format(Value: &Value, Locale: &Locale) -> Result<String> {
    Ok(crate::Views::Resources::Candidates(Value, Locale, None)?.Unstyled())
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn ClientRejectsCrossSessionStaleOrDifferentCandidateAcknowledgements() {
        let Digest = "A".repeat(64);
        let Operation = CandidateCommand::Choose {
            Session: "s".into(),
            Attempt: "A".into(),
            Decision: ModelCandidateDecision {
                ResultDigest: Digest.clone(),
                CandidateId: "Second".into(),
            },
        };
        let Valid = json!({"Sequence":1,"AttemptId":"a","ResultId":"r","ResultDigest":Digest,"Owner":{"Kind":"Run","SessionId":"s","RunId":"Run"},"Policy":{"Kind":"Manual"},"CandidateId":"Second"});
        Operation
            .ValidateResponse("ModelSelectionSummary", &Valid)
            .unwrap();
        for (Pointer, Changed) in [
            ("/Owner/SessionId", json!("foreign")),
            ("/AttemptId", json!("foreign")),
            ("/ResultDigest", json!("b".repeat(64))),
            ("/CandidateId", json!("First")),
        ] {
            let mut Forged = Valid.clone();
            *Forged.pointer_mut(Pointer).unwrap() = Changed;
            assert_eq!(
                Operation
                    .ValidateResponse("ModelSelectionSummary", &Forged)
                    .unwrap_err()
                    .Code,
                "Protocol.Identity"
            );
        }
        let List = CandidateCommand::List {
            Session: "s".into(),
            After: 0,
        };
        List.ValidateResponse("ModelSelectionPage", &json!({"Items":[Valid.clone()]}))
            .unwrap();
        assert!(
            List.ValidateResponse(
                "ModelSelectionPage",
                &json!({"Items":[Valid.clone(),Valid.clone()]})
            )
            .is_err()
        );
        assert!(
            List.ValidateResponse(
                "ModelSelectionPage",
                &json!({"Items":[Valid],"NextSequence":2})
            )
            .is_err()
        );
    }
}
