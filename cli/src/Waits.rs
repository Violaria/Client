use crate::Transport::{Failure, Result};
use ArmillaryProtocol::{WorkflowSignalRequest, ValidateDocument};
use serde_json::Value;
/// A Unix millisecond time as RFC 3339; a value that is no time of the
/// calendar is shown as received.
pub fn timestamp(value: &Value) -> String {
    value
        .as_i64()
        .and_then(|milliseconds| {
            time::OffsetDateTime::from_unix_timestamp_nanos(milliseconds as i128 * 1_000_000).ok()
        })
        .and_then(|moment| {
            moment
                .format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .unwrap_or_else(|| value.to_string())
}
pub fn request(bytes: &[u8]) -> Result<WorkflowSignalRequest> {
    if bytes.len() > 131072 {
        return Err(Failure::new(
            "argument.file",
            "Signal request exceeds 128 KiB",
        ));
    }
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| Failure::new("argument.json", error.to_string()))?;
    ValidateDocument("WorkflowSignalRequest", &value)
        .map_err(|error| Failure::new("argument.json", error))?;
    serde_json::from_value(value).map_err(|error| Failure::new("argument.json", error.to_string()))
}
pub fn validateResponse(value: &Value, request: &WorkflowSignalRequest) -> Result<()> {
    ValidateDocument("WorkflowWait", value).map_err(|error| Failure::new("protocol.invalid", error))?;
    if value["stepPath"] != request.stepPath
        || value["signal"] != request.signal
        || value["idempotencyKey"] != request.idempotencyKey
        || value["kind"] != "signal"
    {
        return Err(Failure::new(
            "protocol.identity",
            "Signal response belongs to another wait",
        ));
    }
    Ok(())
}
#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn signalIdentityAndPathAreChecked() {
        let signalRequest = request(
            br#"{"stepPath":"outer/0/gate","signal":"go","idempotencyKey":"one","payload":null}"#,
        )
        .unwrap();
        let mut reply = serde_json::json!({"stepPath":signalRequest.stepPath,"signal":"go","idempotencyKey":"one","kind":"signal","state":"ready","deadlineUnixMs":1000});
        validateResponse(&reply, &signalRequest).unwrap();
        reply["stepPath"] = serde_json::json!("other");
        assert!(validateResponse(&reply, &signalRequest).is_err());
        assert!(
            request(
                br#"{"stepPath":"../gate","signal":"go","idempotencyKey":"one","payload":null}"#
            )
            .is_err()
        );
    }
}
