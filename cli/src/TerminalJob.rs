//! A terminal's bytes become an isolated screen; only explicit actions become input.
pub mod Filter;
pub mod Intent;
pub mod Screen;
use crate::Transport::{Failure, Result};
use ArmillaryProtocol::{
    JobInteractionRequest, LimitJobInteractions, LimitJobObservationBytes, LimitPtyInputBytes,
    LimitPtyOutputBytes, PtyIdentity, PtyState, PtyView, ValidateDocument,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

pub fn Invalid(Detail: &str) -> Failure {
    Failure::New("Protocol.Invalid", Detail)
}
pub fn Identity() -> Failure {
    Failure::New(
        "Protocol.Identity",
        "Terminal execution identity or cursor differs",
    )
}

pub fn Observation(Value: &Value, Session: &str, Job: &str) -> Result<(PtyView, Vec<u8>)> {
    ValidateDocument("JobObservation", Value).map_err(|Error| Invalid(&Error))?;
    if serde_json::to_vec(Value)
        .map_err(|Error| Invalid(&Error.to_string()))?
        .len()
        > LimitJobObservationBytes as usize
    {
        return Err(Invalid("Terminal observation exceeds its limit"));
    }
    let (View, Bytes) = View(&Value["Value"])?;
    if View.Identity.SessionId != Session || View.Identity.JobId != Job {
        return Err(Identity());
    }
    Ok((View, Bytes))
}

pub fn View(Value: &Value) -> Result<(PtyView, Vec<u8>)> {
    ValidateDocument("PtyView", Value).map_err(|Error| Invalid(&Error))?;
    let View: PtyView =
        serde_json::from_value(Value.clone()).map_err(|Error| Invalid(&Error.to_string()))?;
    let Bytes = STANDARD
        .decode(&View.Data)
        .map_err(|_| Invalid("Invalid terminal bytes"))?;
    let First: u64 = View.FirstCursor.parse().map_err(|_| Identity())?;
    let Next: u64 = View.NextCursor.parse().map_err(|_| Identity())?;
    if Bytes.len() > LimitPtyOutputBytes as usize
        || STANDARD.encode(&Bytes) != View.Data
        || Next.checked_sub(First) != Some(Bytes.len() as u64)
        || View.AppliedSequence.parse::<u64>().is_err()
    {
        return Err(Invalid("Terminal byte range differs"));
    }
    Ok((View, Bytes))
}

pub fn Request(View: &PtyView, Operation: Value) -> Result<JobInteractionRequest> {
    if View.State != PtyState::Running || View.CancelRequested {
        return Err(Failure::New(
            "Job.InteractionConflict",
            "Terminal no longer accepts input",
        ));
    }
    ValidateDocument("TerminalInteraction", &Operation).map_err(|Error| Invalid(&Error))?;
    let Sequence = View
        .AppliedSequence
        .parse::<u64>()
        .map_err(|_| Identity())?
        .checked_add(1)
        .filter(|Value| *Value <= LimitJobInteractions)
        .ok_or_else(|| Failure::New("Job.InteractionConflict", "Terminal input limit reached"))?;
    Ok(JobInteractionRequest {
        Sequence: Sequence.to_string(),
        Operation,
    })
}

pub fn Input(Text: &str, Newline: bool) -> Result<Value> {
    if Text
        .chars()
        .any(|Character| Character.is_control() && !matches!(Character, '\n' | '\t'))
    {
        return Err(Failure::New(
            "Argument.Invalid",
            "Use named keys for terminal controls",
        ));
    }
    let Bytes = format!("{Text}{}", if Newline { "\n" } else { "" });
    InputBytes(Bytes.as_bytes())
}

pub fn InputBytes(Bytes: &[u8]) -> Result<Value> {
    if Bytes.is_empty() || Bytes.len() > LimitPtyInputBytes as usize {
        return Err(Failure::New(
            "Argument.Invalid",
            "Terminal input exceeds its byte limit",
        ));
    }
    Ok(json!({"Kind":"Input","Data":STANDARD.encode(Bytes)}))
}

pub fn SameIdentity(Left: &PtyIdentity, Right: &PtyIdentity) -> Result<()> {
    if Left != Right {
        return Err(Identity());
    }
    Ok(())
}
