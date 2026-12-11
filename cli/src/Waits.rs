use crate::Transport::{Failure, Result};
use ArmillaryProtocol::{ValidateDocument, WorkflowSignalRequest};
use serde_json::Value;
/// A Unix millisecond time as RFC 3339; a value that is no time of the
/// calendar is shown as received.
pub fn Timestamp(Value: &Value) -> String {
    Value
        .as_i64()
        .and_then(|Milliseconds| {
            time::OffsetDateTime::from_unix_timestamp_nanos(Milliseconds as i128 * 1_000_000).ok()
        })
        .and_then(|Moment| {
            Moment
                .format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .unwrap_or_else(|| Value.to_string())
}
pub fn Request(Bytes: &[u8]) -> Result<WorkflowSignalRequest> {
    if Bytes.len() > 131072 {
        return Err(Failure::New(
            "Argument.File",
            "Signal request exceeds 128 KiB",
        ));
    }
    let Value: Value = serde_json::from_slice(Bytes)
        .map_err(|Error| Failure::New("Argument.Json", Error.to_string()))?;
    ValidateDocument("WorkflowSignalRequest", &Value)
        .map_err(|Error| Failure::New("Argument.Json", Error))?;
    serde_json::from_value(Value).map_err(|Error| Failure::New("Argument.Json", Error.to_string()))
}
pub fn ValidateResponse(Value: &Value, Request: &WorkflowSignalRequest) -> Result<()> {
    ValidateDocument("WorkflowWait", Value)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    if Value["StepPath"] != Request.StepPath
        || Value["Signal"] != Request.Signal
        || Value["IdempotencyKey"] != Request.IdempotencyKey
        || Value["Kind"] != "Signal"
    {
        return Err(Failure::New(
            "Protocol.Identity",
            "Signal response belongs to another wait",
        ));
    }
    Ok(())
}
#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn SignalIdentityAndPathAreChecked() {
        let SignalRequest = Request(
            br#"{"stepPath":"outer/0/gate","signal":"go","idempotencyKey":"one","payload":null}"#,
        )
        .unwrap();
        let mut Reply = serde_json::json!({"StepPath":SignalRequest.StepPath,"Signal":"go","IdempotencyKey":"one","Kind":"Signal","State":"Ready","DeadlineUnixMs":1000});
        ValidateResponse(&Reply, &SignalRequest).unwrap();
        Reply["StepPath"] = serde_json::json!("other");
        assert!(ValidateResponse(&Reply, &SignalRequest).is_err());
        assert!(
            Request(
                br#"{"stepPath":"../gate","signal":"go","idempotencyKey":"one","payload":null}"#
            )
            .is_err()
        );
    }
}
