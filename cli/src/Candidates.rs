mod Intent;
mod Terminal;
use crate::{
    Locale,
    Ports::{CandidateCommand, ClientPort, Command},
    Transport::{Failure, Result},
};
use ArmillaryProtocol::{ModelCandidateDecision, RunCandidateRecoveryRequest, ValidateDocument};
pub use Intent::{CandidateMutation, CandidateSubmission, directory};
use serde_json::{Value, json};
pub use Terminal::{TerminalAction, terminalAction, terminalFormat};

pub fn parse(matches: &clap::ArgMatches, session: &str) -> Result<CandidateCommand> {
    let (verb, arguments) = matches
        .subcommand()
        .ok_or_else(|| Failure::new("argument.command", "Candidate command required"))?;
    let value = |key: &str| {
        arguments
            .get_one::<String>(key)
            .cloned()
            .ok_or_else(|| Failure::new("argument.required", format!("Missing {key}")))
    };
    let session = session.to_owned();
    Ok(match verb {
        "list" => CandidateCommand::List {
            session,
            after: value("after")?
                .parse::<u64>()
                .ok()
                .filter(|cursor| *cursor <= 9_007_199_254_740_991)
                .ok_or_else(|| Failure::new("argument.number", "Invalid selection cursor"))?,
        },
        "get" => CandidateCommand::Get {
            session,
            attempt: value("attempt")?,
        },
        "choose" => {
            let decision = ModelCandidateDecision {
                resultDigest: value("digest")?,
                candidateId: value("candidate")?,
            };
            ValidateDocument("ModelCandidateDecision", &json!(decision))
                .map_err(|error| Failure::new("argument.invalid", error))?;
            CandidateCommand::Choose {
                session,
                attempt: value("attempt")?,
                decision,
            }
        }
        "recover" => {
            let request = RunCandidateRecoveryRequest {
                attemptId: value("attempt")?,
                resultDigest: value("digest")?,
            };
            ValidateDocument("RunCandidateRecoveryRequest", &json!(request))
                .map_err(|error| Failure::new("argument.invalid", error))?;
            let key = value("key")?;
            if key.is_empty() || key.len() > 128 {
                return Err(Failure::new(
                    "argument.invalid",
                    "Recovery key must contain 1..128 bytes",
                ));
            }
            CandidateCommand::Recover {
                session,
                run: value("run")?,
                key,
                request,
            }
        }
        _ => {
            return Err(Failure::new(
                "argument.command",
                "Unknown candidate command",
            ));
        }
    })
}
pub async fn execute(client: &ClientPort, noun: &clap::ArgMatches, session: &str) -> Result<Value> {
    let operation = parse(noun, session)?;
    if client.isLocal()
        && matches!(
            operation,
            CandidateCommand::Choose { .. } | CandidateCommand::Recover { .. }
        )
    {
        return Err(Failure::new(
            "candidate.localInteractiveRequired",
            "Use the persistent TUI for local candidate mutations; one-shot commands close the Host",
        ));
    }
    client.request(Command::Candidate(operation)).await
}
pub fn format(value: &Value, locale: &Locale) -> Result<String> {
    Ok(crate::Views::Resources::candidates(value, locale, None)?.unstyled())
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn clientRejectsCrossSessionStaleOrDifferentCandidateAcknowledgements() {
        let digest = "a".repeat(64);
        let operation = CandidateCommand::Choose {
            session: "s".into(),
            attempt: "a".into(),
            decision: ModelCandidateDecision {
                resultDigest: digest.clone(),
                candidateId: "second".into(),
            },
        };
        let valid = json!({"sequence":1,"attemptId":"a","resultId":"r","resultDigest":digest,"owner":{"kind":"run","sessionId":"s","runId":"run"},"policy":{"kind":"manual"},"candidateId":"second"});
        operation
            .ValidateResponse("ModelSelectionSummary", &valid)
            .unwrap();
        for (pointer, changed) in [
            ("/owner/sessionId", json!("foreign")),
            ("/attemptId", json!("foreign")),
            ("/resultDigest", json!("b".repeat(64))),
            ("/candidateId", json!("first")),
        ] {
            let mut forged = valid.clone();
            *forged.pointer_mut(pointer).unwrap() = changed;
            assert_eq!(
                operation
                    .ValidateResponse("ModelSelectionSummary", &forged)
                    .unwrap_err()
                    .code,
                "protocol.identity"
            );
        }
        let list = CandidateCommand::List {
            session: "s".into(),
            after: 0,
        };
        list.ValidateResponse("ModelSelectionPage", &json!({"items":[valid.clone()]}))
            .unwrap();
        assert!(
            list.ValidateResponse(
                "ModelSelectionPage",
                &json!({"items":[valid.clone(),valid.clone()]})
            )
            .is_err()
        );
        assert!(
            list.ValidateResponse(
                "ModelSelectionPage",
                &json!({"items":[valid],"nextSequence":2})
            )
            .is_err()
        );
    }
}
