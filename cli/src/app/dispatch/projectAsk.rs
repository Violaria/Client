//! Tools the operator answers: questions, plans, messages and client settings.
use super::{
    Invocation,
    project::{Conversation, Input, approve, ask, fault},
};
use crate::{
    app::state::saveSettings,
    messages::Message as M,
    output,
    present::{Role, Text, dim, plain, span},
    transport::{Failure, Result},
};
use armillaryProject::Project;
use armillaryProtocol::{ModelCallTool, ToolCall};
use serde_json::{Value, json};
use std::io::{self, IsTerminal};

/// Whether this client answers a tool call without running anything.
pub(super) fn answers(tool: &str) -> bool {
    matches!(
        tool,
        "AskUserQuestion" | "EnterPlanMode" | "ExitPlanMode" | "SendUserMessage" | "Config"
    )
}

pub(super) fn definitions(brief: bool) -> Vec<ModelCallTool> {
    let tool = |name: &str, description: &str, inputSchema: Value| ModelCallTool {
        name: name.into(),
        description: description.into(),
        inputSchema,
    };
    let mut tools = vec![tool(
        "Config",
        "Read or change a setting of the operator's client: language, location (latitude,longitude), model or brief. Omit value to read. The operator approves changes.",
        json!({"type":"object","required":["setting"],"additionalProperties":false,"properties":{
            "setting":{"enum":["language","location","model","brief"]},"value":{"type":"string"}}}),
    )];
    if brief {
        tools.push(tool(
            "SendUserMessage",
            "Send the operator a message in Markdown. In brief mode they see only these messages.",
            json!({"type":"object","required":["message"],"additionalProperties":false,"properties":{
                "message":{"type":"string"},
                "attachments":{"type":"array","items":{"type":"string"}},
                "status":{"enum":["normal","proactive"]}}}),
        ));
    }
    tools
}

pub(super) async fn answer(
    inv: &Invocation<'_>,
    project: &mut Project,
    input: &mut Input,
    state: &mut Conversation<'_>,
    call: &ToolCall,
) -> Result<Value> {
    match call.name.as_str() {
        "SendUserMessage" => {
            markdown(text(&call.arguments, "message")?);
            for path in call.arguments["attachments"]
                .as_array()
                .into_iter()
                .flatten()
            {
                if let Some(path) = path.as_str() {
                    output::notice(path);
                }
            }
            state.messaged = true;
            Ok(json!({"delivered":true}))
        }
        "Config" => config(inv, input, state, &call.arguments).await,
        "EnterPlanMode" => {
            output::notice(inv.locale.t(M::ProjectPlanEnter));
            if !approve(inv, input).await? {
                return Err(fault("The operator declined plan mode"));
            }
            project.planning = true;
            Ok(json!({"planMode":true}))
        }
        "ExitPlanMode" => {
            present()?;
            markdown(text(&call.arguments, "plan")?);
            let reply = ask(input, &inv.locale.t(M::ProjectPlanApprove)).await?;
            if reply.trim().eq_ignore_ascii_case("y") {
                project.planning = false;
                return Ok(json!({"approved":true}));
            }
            Ok(json!({"approved":false,"feedback":reply}))
        }
        _ => questions(inv, input, &call.arguments).await,
    }
}

pub(super) fn markdown(text: &str) {
    let mut document = Text::default();
    crate::terminal::renderMarkdown(&mut document, text);
    output::show(&document);
}
fn text<'a>(arguments: &'a Value, name: &str) -> Result<&'a str> {
    arguments[name]
        .as_str()
        .ok_or_else(|| fault(format!("Missing string: {name}")))
}
/// Whether an operator can answer at the terminal.
fn present() -> Result<()> {
    if io::stdin().is_terminal() && io::stderr().is_terminal() {
        return Ok(());
    }
    Err(fault("No operator is at the terminal"))
}

async fn questions(inv: &Invocation<'_>, input: &mut Input, arguments: &Value) -> Result<Value> {
    present()?;
    let questions = arguments["questions"]
        .as_array()
        .filter(|questions| (1..=4).contains(&questions.len()))
        .ok_or_else(|| fault("Expected one to four questions"))?;
    let mut answers = Vec::new();
    for question in questions {
        let labels: Vec<&str> = question["options"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|option| option["label"].as_str())
            .collect();
        if !(2..=4).contains(&labels.len()) {
            return Err(fault("Expected two to four options"));
        }
        let mut shown = Text::default();
        let title = text(question, "question")?;
        shown.row(vec![span(title, Role::Strong)]);
        for (index, label) in labels.iter().enumerate() {
            let mut row = vec![
                span(format!("  {}. ", index + 1), Role::Accent),
                plain(label),
            ];
            if let Some(description) = question["options"][index]["description"].as_str() {
                row.push(dim(format!("  {description}")));
            }
            shown.row(row);
        }
        output::showNotice(&shown);
        let reply = ask(input, &inv.locale.t(M::ProjectAnswer)).await?;
        let several = question["multiSelect"] == true;
        answers.push(json!({"question":title,"answer":choice(&reply, &labels, several)}));
    }
    Ok(json!({"answers":answers}))
}
/// The labels a reply of option numbers names; any other reply is the answer itself.
fn choice(reply: &str, labels: &[&str], several: bool) -> String {
    let chosen: Option<Vec<&str>> = reply
        .split([',', '，', ' '])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let number: usize = part.parse().ok()?;
            labels.get(number.checked_sub(1)?).copied()
        })
        .collect();
    match chosen {
        Some(chosen) if chosen.len() == 1 || (several && !chosen.is_empty()) => chosen.join(", "),
        _ => reply.to_owned(),
    }
}

async fn config(
    inv: &Invocation<'_>,
    input: &mut Input,
    state: &mut Conversation<'_>,
    arguments: &Value,
) -> Result<Value> {
    let setting = text(arguments, "setting")?;
    let Some(value) = arguments.get("value") else {
        let value = match setting {
            "language" => json!(state.settings.language),
            "location" => json!(state.settings.location),
            "model" => json!(state.model),
            "brief" => json!(state.brief),
            _ => return Err(fault("Unknown setting")),
        };
        return Ok(json!({"setting":setting,"value":value}));
    };
    let value = value.as_str().ok_or_else(|| fault("Expected a string"))?;
    output::showNotice(&crate::present::record(
        &json!({"setting":setting,"value":value}),
    ));
    if !approve(inv, input).await? {
        return Err(fault("User approval not granted"));
    }
    match setting {
        "language" => {
            if !crate::registry::LANGUAGES.contains(&value) {
                return Err(fault(format!(
                    "Expected one of {}",
                    crate::registry::LANGUAGES.join(", ")
                )));
            }
            state.settings.language = Some(value.into());
            saveSettings(state.settings)?;
        }
        "location" => {
            let location = value
                .split_once(',')
                .and_then(|(latitude, longitude)| {
                    Some(crate::sky::Location {
                        latitude: latitude.trim().parse().ok()?,
                        longitude: longitude.trim().parse().ok()?,
                    })
                })
                .filter(|location| location.onEarth())
                .ok_or_else(|| fault("Expected latitude,longitude in degrees"))?;
            state.settings.location = Some(location);
            saveSettings(state.settings)?;
        }
        "model" => state.model = Some(super::project::named(inv, value).await?),
        "brief" => {
            state.brief = value.parse().map_err(|_| fault("Expected true or false"))?;
        }
        _ => return Err(Failure::new("project.failed", "Unknown setting")),
    }
    Ok(json!({"setting":setting,"value":value}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repliesNameOptionsOrAreTheAnswer() {
        let labels = ["One", "Two"];
        for (reply, several, expected) in [
            ("2", false, "Two"),
            ("1, 2", true, "One, Two"),
            ("1, 2", false, "1, 2"),
            ("3", false, "3"),
            ("0", false, "0"),
            ("neither", true, "neither"),
            ("", true, ""),
        ] {
            assert_eq!(choice(reply, &labels, several), expected);
        }
    }
}
