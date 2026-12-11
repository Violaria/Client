use super::*;
use crate::App::Submission::SubmissionRequest;

pub enum TerminalAction {
    Query(CandidateCommand),
    Mutate(CandidateMutation),
    Pending,
    Retry,
}
pub fn ParseTerminalAction(Text: &str, Session: Option<&str>) -> Result<Option<TerminalAction>> {
    let Args: Vec<_> = Text.split_whitespace().collect();
    let Some(("/candidate", Args)) = Args.split_first().map(|(Noun, Rest)| (*Noun, Rest)) else {
        return Ok(None);
    };
    let Session = Session
        .ok_or_else(|| Failure::New("Argument.Session", "Select a Session"))?
        .to_owned();
    let Invalid = || Failure::New("Argument.Command", "Invalid candidate command");
    let Action = match Args {
        ["List"] => TerminalAction::Query(CandidateCommand::List { Session, After: 0 }),
        ["List", Cursor] => TerminalAction::Query(CandidateCommand::List {
            Session,
            After: Cursor
                .parse::<u64>()
                .ok()
                .filter(|Sequence| *Sequence <= 9_007_199_254_740_991)
                .ok_or_else(Invalid)?,
        }),
        ["Get", Attempt] => TerminalAction::Query(CandidateCommand::Get {
            Session,
            Attempt: (*Attempt).into(),
        }),
        ["Choose", Attempt, Digest, Candidate] => {
            TerminalAction::Mutate(CandidateMutation::Choose {
                Attempt: (*Attempt).into(),
                Decision: ModelCandidateDecision {
                    ResultDigest: (*Digest).into(),
                    CandidateId: (*Candidate).into(),
                },
            })
        }
        ["Recover", Run, Attempt, Digest] => TerminalAction::Mutate(CandidateMutation::Recover {
            Run: (*Run).into(),
            Request: RunCandidateRecoveryRequest {
                AttemptId: (*Attempt).into(),
                ResultDigest: (*Digest).into(),
            },
        }),
        ["Pending"] => TerminalAction::Pending,
        ["Retry"] => TerminalAction::Retry,
        _ => return Err(Invalid()),
    };
    if let TerminalAction::Mutate(Mutation) = &Action {
        Mutation.ValidateRequest()?;
    }
    Ok(Some(Action))
}

pub fn TerminalFormat(Value: &Value, Locale: &Locale) -> Result<String> {
    super::Format(Value, Locale)
}
