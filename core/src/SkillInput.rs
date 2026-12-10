//! Parse an invocation against the catalog in the Host snapshot.
use crate::Transport::{Failure,Result};
use ArmillaryProtocol::{SkillInvocation,ParseSkillCommand};
use serde_json::Value;
fn leading(input: &str) -> usize {
    input.len()
        - input
            .trim_start_matches(|character: char| {
                (character.is_whitespace() && character != '\u{0085}') || character == '\u{feff}'
            })
            .len()
}
/// Splits a draft into its text and the skill it invokes. The Session's
/// catalog comes from its snapshot; until one is loaded no skill is offered.
pub fn input(
    mut text: String,
    snapshot: Option<&Value>,
) -> Result<(String, Option<SkillInvocation>)> {
    let start = leading(&text);
    if text[start..].starts_with("//") {
        text.remove(start);
        return Ok((text, None));
    }
    if !text[start..].starts_with('/') {
        return Ok((text, None));
    }
    let selector = ParseSkillCommand(&text).ok_or_else(|| {
        Failure::new(
            "skill.command",
            "Invalid skill command; use // for literal text",
        )
    })?;
    let invocable = snapshot.is_some_and(|snapshot| {
        let skill = &snapshot["configSnapshot"]["skillDefinitions"][&selector.skill];
        skill.is_object() && skill["userInvocable"] != false
    });
    if !invocable {
        return Err(Failure::new(
            "skill.notFound",
            "Skill is not available for user invocation in this Session",
        ));
    }
    Ok((text, Some(selector)))
}
pub fn draft(input: &str, skill: Option<&SkillInvocation>) -> String {
    let mut text = input.to_owned();
    let start = leading(&text);
    if skill.is_none() && text[start..].starts_with('/') {
        text.insert(start, '/');
    }
    text
}
