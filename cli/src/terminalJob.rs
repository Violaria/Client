//! A terminal's bytes become an isolated screen; only explicit actions become input.
pub mod filter;
pub mod intent;
pub mod screen;
use crate::transport::{Failure, Result};
use armillaryProtocol::{
    JobInteractionRequest, LIMIT_JOB_INTERACTIONS, LIMIT_JOB_OBSERVATION_BYTES,
    LIMIT_PTY_INPUT_BYTES, LIMIT_PTY_OUTPUT_BYTES, PtyIdentity, PtyState, PtyView, validate,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

pub fn invalid(detail: &str) -> Failure {
    Failure::new("protocol.invalid", detail)
}
pub fn identity() -> Failure {
    Failure::new(
        "protocol.identity",
        "Terminal execution identity or cursor differs",
    )
}

pub fn observation(value: &Value, session: &str, job: &str) -> Result<(PtyView, Vec<u8>)> {
    validate("JobObservation", value).map_err(|error| invalid(&error))?;
    if serde_json::to_vec(value)
        .map_err(|error| invalid(&error.to_string()))?
        .len()
        > LIMIT_JOB_OBSERVATION_BYTES as usize
    {
        return Err(invalid("Terminal observation exceeds its limit"));
    }
    let (view, bytes) = view(&value["value"])?;
    if view.identity.sessionId != session || view.identity.jobId != job {
        return Err(identity());
    }
    Ok((view, bytes))
}

pub fn view(value: &Value) -> Result<(PtyView, Vec<u8>)> {
    validate("PtyView", value).map_err(|error| invalid(&error))?;
    let view: PtyView =
        serde_json::from_value(value.clone()).map_err(|error| invalid(&error.to_string()))?;
    let bytes = STANDARD
        .decode(&view.data)
        .map_err(|_| invalid("Invalid terminal bytes"))?;
    let first: u64 = view.firstCursor.parse().map_err(|_| identity())?;
    let next: u64 = view.nextCursor.parse().map_err(|_| identity())?;
    if bytes.len() > LIMIT_PTY_OUTPUT_BYTES as usize
        || STANDARD.encode(&bytes) != view.data
        || next.checked_sub(first) != Some(bytes.len() as u64)
        || view.appliedSequence.parse::<u64>().is_err()
    {
        return Err(invalid("Terminal byte range differs"));
    }
    Ok((view, bytes))
}

pub fn request(view: &PtyView, operation: Value) -> Result<JobInteractionRequest> {
    if view.state != PtyState::Running || view.cancelRequested {
        return Err(Failure::new(
            "job.interactionConflict",
            "Terminal no longer accepts input",
        ));
    }
    validate("TerminalInteraction", &operation).map_err(|error| invalid(&error))?;
    let sequence = view
        .appliedSequence
        .parse::<u64>()
        .map_err(|_| identity())?
        .checked_add(1)
        .filter(|value| *value <= LIMIT_JOB_INTERACTIONS)
        .ok_or_else(|| Failure::new("job.interactionConflict", "Terminal input limit reached"))?;
    Ok(JobInteractionRequest {
        sequence: sequence.to_string(),
        operation,
    })
}

pub fn input(text: &str, newline: bool) -> Result<Value> {
    if text
        .chars()
        .any(|character| character.is_control() && !matches!(character, '\n' | '\t'))
    {
        return Err(Failure::new(
            "argument.invalid",
            "Use named keys for terminal controls",
        ));
    }
    let bytes = format!("{text}{}", if newline { "\n" } else { "" });
    inputBytes(bytes.as_bytes())
}

pub fn inputBytes(bytes: &[u8]) -> Result<Value> {
    if bytes.is_empty() || bytes.len() > LIMIT_PTY_INPUT_BYTES as usize {
        return Err(Failure::new(
            "argument.invalid",
            "Terminal input exceeds its byte limit",
        ));
    }
    Ok(json!({"kind":"input","data":STANDARD.encode(bytes)}))
}

pub fn sameIdentity(left: &PtyIdentity, right: &PtyIdentity) -> Result<()> {
    if left != right {
        return Err(identity());
    }
    Ok(())
}
