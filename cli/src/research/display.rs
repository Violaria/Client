use super::*;
use crate::{Locale, messages::Message as M, tools::ToolCatalog, wire::pretty};
pub fn format(view: &View, locale: &Locale) -> Result<String> {
    Ok(crate::views::resources::research(view, locale, None)?.unstyled())
}

/// Shared progress and final result rendering; protocol fields remain inspectable.
pub fn progress(
    event: &str,
    payload: &Value,
    locale: &Locale,
    tools: &ToolCatalog,
) -> Result<Option<String>> {
    let text = if event == "tool.intent" && payload["preview"]["kind"] == "research" {
        let Some(preview) = crate::effects::preview(&payload["preview"], locale)? else {
            return Ok(None);
        };
        format!("{}\n{preview}", locale.t(M::ResearchPending))
    } else if event == "tool.result"
        && payload["name"]
            .as_str()
            .is_some_and(|name| tools.presentsResearch(name))
    {
        let heading = locale.t(if payload["isError"] == true {
            M::ResearchError
        } else {
            M::ResearchReceipt
        });
        // A result that failed before its effect carries no receipt.
        let receipt = crate::effects::receipt(&payload["receipt"], locale)?.unwrap_or_default();
        format!("{heading}\n{receipt}\n{}", pretty(&payload["content"]))
    } else {
        return Ok(None);
    };
    Ok(Some(crate::output::printable(&text)))
}
