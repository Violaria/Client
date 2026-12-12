use crate::{
    Locale,
    Messages::Message as M,
    Transport::{Failure, Result},
    Wire::{Pretty, Text},
};
/// A workflow step path as it is sent in the `stepPath` query parameter:
/// identifiers separated by slashes.
pub use ArmillaryClientCore::ResponseIdentity::ValidateStepPath as StepPath;
use serde_json::Value;
pub fn Validate(Page: &Value, Path: &str, After: u64) -> Result<()> {
    ArmillaryProtocol::ValidateDocument("WorkflowActivityPage", Page)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    let mut Previous = After;
    for Item in Page["Items"].as_array().expect("Validated page") {
        let Sequence = Item["Sequence"]
            .as_str()
            .and_then(|Text| Text.parse::<u64>().ok())
            .ok_or_else(|| Failure::New("Protocol.Invalid", "Invalid activity sequence"))?;
        if Item["StepPath"] != Path || Sequence <= Previous {
            return Err(Failure::New(
                "Protocol.Identity",
                "Activity path or order differs",
            ));
        }
        if Item["Kind"] == "Tool" && Item.get("Result").is_some() {
            ArmillaryProtocol::ValidateDocument("ToolResult", &Item["Result"])
                .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
        }
        if let Some(Approval) = Item.get("Approval")
            && (Approval["Workflow"]["StepPath"] != Path
                || Approval["Workflow"]["Attempt"] != Item["Attempt"]
                || Approval["Call"]["Id"] != Item["Id"])
        {
            return Err(Failure::New(
                "Protocol.Identity",
                "Approval differs from its activity",
            ));
        }
        Previous = Sequence;
    }
    if Page["NextCursor"]
        .as_str()
        .and_then(|Text| Text.parse::<u64>().ok())
        != Some(Previous)
    {
        return Err(Failure::New("Protocol.Invalid", "Activity cursor differs"));
    }
    Ok(())
}
/// The text of a `WorkflowActivityPage`.
pub fn Render(Page: &Value, Locale: &Locale) -> Result<String> {
    let mut Lines = Locale.T(M::WorkflowActivity);
    for Item in crate::Wire::Items(Page, "Items")? {
        Lines.push_str(&format!(
            "\n\n{} · {} · {} · {}\n{}: {}\n{}: {}",
            Text(Item, "Sequence")?,
            Text(Item, "StepPath")?,
            Locale.T(if Item["Kind"] == "Model" {
                M::ActivityModel
            } else {
                M::ActivityTool
            }),
            Locale.State(Text(Item, "State")?),
            Locale.T(M::WorkflowInput),
            Pretty(&Item["Request"]),
            Locale.T(M::WorkflowOutput),
            Pretty(&Item["Result"])
        ));
        if let Some(Preview) = crate::Effects::Preview(&Item["Preview"], Locale)? {
            Lines.push_str(&format!("\n{Preview}"));
        }
        if let Some(Approval) = Item.get("Approval") {
            if let Some(Notice) = crate::Hooks::Notice(Approval, Locale)? {
                Lines.push_str(&format!("\n{Notice}"));
            }
            Lines.push_str(&format!(
                "\n{} · {}",
                crate::Effects::WorkflowScope(Approval, Locale)?,
                Locale.State(Text(Approval, "Status")?)
            ));
        }
        if Item["ReconciliationRequired"] == true {
            Lines.push_str(&format!("\n{}", Locale.T(M::WorkflowReconcileHint)));
        }
        if let Some(Note) = Item["ReconciliationNote"].as_str() {
            Lines.push_str(&format!("\n{}: {Note}", Locale.T(M::JobReconcileNote)));
        }
        if let Some(Reserved) = Item["ReservedTokens"].as_u64() {
            Lines.push_str(&format!(
                "\n{}: {Reserved} · {}: {}",
                Locale.T(M::ActivityReserved),
                Locale.T(M::ActivityUsed),
                Item["OutputTokens"]
            ));
        }
    }
    Lines.push_str(&format!(
        "\n{}: {}",
        Locale.T(M::JobOutputCursor),
        Text(Page, "NextCursor")?
    ));
    Ok(Lines)
}

#[cfg(test)]
mod Tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn ValidatesScopedPagesAndLosslessCursors() {
        assert_eq!(StepPath("batch/0/agent").unwrap(), "batch/0/agent");
        for Path in ["", "../agent", "batch//agent", "agent&after=9"] {
            assert!(StepPath(Path).is_err());
        }
        let Page = json!({"Items":[{"Sequence":"9007199254740993","Id":"Call","StepPath":"batch/0/agent","Attempt":1,"Kind":"Model","State":"Completed","Request":{},"StartedAt":"now","UpdatedAt":"now"}],"NextCursor":"9007199254740993","Complete":true});
        Validate(&Page, "batch/0/agent", 9007199254740992).unwrap();
        assert!(Validate(&Page, "batch/1/agent", 0).is_err());
        assert!(Validate(&Page, "batch/0/agent", 9007199254740993).is_err());
        let mut Invalid = Page;
        Invalid["NextCursor"] = json!("9007199254740994");
        assert!(Validate(&Invalid, "batch/0/agent", 0).is_err());
    }
}
