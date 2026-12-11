use super::*;
use crate::{Locale, Messages::Message as M, Tools::ToolCatalog, Wire::Pretty};
pub fn Format(View: &View, Locale: &Locale) -> Result<String> {
    Ok(crate::Views::Resources::Research(View, Locale, None)?.Unstyled())
}

/// Shared progress and final result rendering; protocol fields remain inspectable.
pub fn Progress(
    Event: &str,
    Payload: &Value,
    Locale: &Locale,
    Tools: &ToolCatalog,
) -> Result<Option<String>> {
    let Text = if Event == "Tool.Intent" && Payload["Preview"]["Kind"] == "Research" {
        let Some(Preview) = crate::Effects::Preview(&Payload["Preview"], Locale)? else {
            return Ok(None);
        };
        format!("{}\n{Preview}", Locale.T(M::ResearchPending))
    } else if Event == "Tool.Result"
        && Payload["Name"]
            .as_str()
            .is_some_and(|Name| Tools.PresentsResearch(Name))
    {
        let Heading = Locale.T(if Payload["IsError"] == true {
            M::ResearchError
        } else {
            M::ResearchReceipt
        });
        // A result that failed before its effect carries no receipt.
        let Receipt = crate::Effects::Receipt(&Payload["Receipt"], Locale)?.unwrap_or_default();
        format!("{Heading}\n{Receipt}\n{}", Pretty(&Payload["Content"]))
    } else {
        return Ok(None);
    };
    Ok(Some(crate::Output::Printable(&Text)))
}
