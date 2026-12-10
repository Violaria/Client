use super::*;
use crate::app::submission::SubmissionRequest;

pub enum TerminalAction {
    Query(CandidateCommand),
    Mutate(CandidateMutation),
    Pending,
    Retry,
}
pub fn terminalAction(text: &str, session: Option<&str>) -> Result<Option<TerminalAction>> {
    let args: Vec<_> = text.split_whitespace().collect();
    let Some(("/candidate", args)) = args.split_first().map(|(noun, rest)| (*noun, rest)) else {
        return Ok(None);
    };
    let session = session
        .ok_or_else(|| Failure::new("argument.session", "Select a Session"))?
        .to_owned();
    let invalid = || Failure::new("argument.command", "Invalid candidate command");
    let action = match args {
        ["list"] => TerminalAction::Query(CandidateCommand::List { session, after: 0 }),
        ["list", cursor] => TerminalAction::Query(CandidateCommand::List {
            session,
            after: cursor
                .parse::<u64>()
                .ok()
                .filter(|sequence| *sequence <= 9_007_199_254_740_991)
                .ok_or_else(invalid)?,
        }),
        ["get", attempt] => TerminalAction::Query(CandidateCommand::Get {
            session,
            attempt: (*attempt).into(),
        }),
        ["choose", attempt, digest, candidate] => {
            TerminalAction::Mutate(CandidateMutation::Choose {
                attempt: (*attempt).into(),
                decision: ModelCandidateDecision {
                    resultDigest: (*digest).into(),
                    candidateId: (*candidate).into(),
                },
            })
        }
        ["recover", run, attempt, digest] => TerminalAction::Mutate(CandidateMutation::Recover {
            run: (*run).into(),
            request: RunCandidateRecoveryRequest {
                attemptId: (*attempt).into(),
                resultDigest: (*digest).into(),
            },
        }),
        ["pending"] => TerminalAction::Pending,
        ["retry"] => TerminalAction::Retry,
        _ => return Err(invalid()),
    };
    if let TerminalAction::Mutate(mutation) = &action {
        mutation.validateRequest()?;
    }
    Ok(Some(action))
}

pub fn terminalFormat(value: &Value, locale: &Locale) -> Result<String> {
    super::format(value, locale)
}
