use crate::{
    Locale,
    messages::Message as M,
    transport::{Failure, Result},
    wire::{pretty, text},
};
use serde_json::Value;
/// A workflow step path as it is sent in the `stepPath` query parameter:
/// identifiers separated by slashes.
pub fn stepPath(path: &str) -> Result<&str> {
    if path.len() > 512 {
        return Err(Failure::new("argument.path", "Step path exceeds 512 bytes"));
    }
    for part in path.split('/') {
        crate::transport::segment(part)?;
    }
    Ok(path)
}
pub fn validate(page: &Value, path: &str, after: u64) -> Result<()> {
    armillaryProtocol::validate("WorkflowActivityPage", page)
        .map_err(|error| Failure::new("protocol.invalid", error))?;
    let mut previous = after;
    for item in page["items"].as_array().expect("Validated page") {
        let sequence = item["sequence"]
            .as_str()
            .and_then(|text| text.parse::<u64>().ok())
            .ok_or_else(|| Failure::new("protocol.invalid", "Invalid activity sequence"))?;
        if item["stepPath"] != path || sequence <= previous {
            return Err(Failure::new(
                "protocol.identity",
                "Activity path or order differs",
            ));
        }
        if item["kind"] == "tool" && item.get("result").is_some() {
            armillaryProtocol::validate("ToolResult", &item["result"])
                .map_err(|error| Failure::new("protocol.invalid", error))?;
        }
        if let Some(approval) = item.get("approval")
            && (approval["workflow"]["stepPath"] != path
                || approval["workflow"]["attempt"] != item["attempt"]
                || approval["call"]["id"] != item["id"])
        {
            return Err(Failure::new(
                "protocol.identity",
                "Approval differs from its activity",
            ));
        }
        previous = sequence;
    }
    if page["nextCursor"]
        .as_str()
        .and_then(|text| text.parse::<u64>().ok())
        != Some(previous)
    {
        return Err(Failure::new("protocol.invalid", "Activity cursor differs"));
    }
    Ok(())
}
/// The text of a `WorkflowActivityPage`.
pub fn render(page: &Value, locale: &Locale) -> Result<String> {
    let mut lines = locale.t(M::WorkflowActivity);
    for item in crate::wire::items(page, "items")? {
        lines.push_str(&format!(
            "\n\n{} · {} · {} · {}\n{}: {}\n{}: {}",
            text(item, "sequence")?,
            text(item, "stepPath")?,
            locale.t(if item["kind"] == "model" {
                M::ActivityModel
            } else {
                M::ActivityTool
            }),
            locale.state(text(item, "state")?),
            locale.t(M::WorkflowInput),
            pretty(&item["request"]),
            locale.t(M::WorkflowOutput),
            pretty(&item["result"])
        ));
        if let Some(preview) = crate::effects::preview(&item["preview"], locale)? {
            lines.push_str(&format!("\n{preview}"));
        }
        if let Some(approval) = item.get("approval") {
            if let Some(notice) = crate::hooks::notice(approval, locale)? {
                lines.push_str(&format!("\n{notice}"));
            }
            lines.push_str(&format!(
                "\n{} · {}",
                crate::effects::workflowScope(approval, locale)?,
                locale.state(text(approval, "status")?)
            ));
        }
        if item["reconciliationRequired"] == true {
            lines.push_str(&format!("\n{}", locale.t(M::WorkflowReconcileHint)));
        }
        if let Some(note) = item["reconciliationNote"].as_str() {
            lines.push_str(&format!("\n{}: {note}", locale.t(M::JobReconcileNote)));
        }
        if let Some(reserved) = item["reservedTokens"].as_u64() {
            lines.push_str(&format!(
                "\n{}: {reserved} · {}: {}",
                locale.t(M::ActivityReserved),
                locale.t(M::ActivityUsed),
                item["outputTokens"]
            ));
        }
    }
    lines.push_str(&format!(
        "\n{}: {}",
        locale.t(M::JobOutputCursor),
        text(page, "nextCursor")?
    ));
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn validatesScopedPagesAndLosslessCursors() {
        assert_eq!(stepPath("batch/0/agent").unwrap(), "batch/0/agent");
        for path in ["", "../agent", "batch//agent", "agent&after=9"] {
            assert!(stepPath(path).is_err());
        }
        let page = json!({"items":[{"sequence":"9007199254740993","id":"call","stepPath":"batch/0/agent","attempt":1,"kind":"model","state":"completed","request":{},"startedAt":"now","updatedAt":"now"}],"nextCursor":"9007199254740993","complete":true});
        validate(&page, "batch/0/agent", 9007199254740992).unwrap();
        assert!(validate(&page, "batch/1/agent", 0).is_err());
        assert!(validate(&page, "batch/0/agent", 9007199254740993).is_err());
        let mut invalid = page;
        invalid["nextCursor"] = json!("9007199254740994");
        assert!(validate(&invalid, "batch/0/agent", 0).is_err());
    }
}
