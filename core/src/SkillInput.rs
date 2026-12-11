//! Parse an invocation against the catalog in the Host snapshot.
use crate::Transport::{Failure, Result};
use ArmillaryProtocol::{ParseSkillCommand, SkillInvocation};
use serde_json::Value;
fn Leading(Input: &str) -> usize {
    Input.len()
        - Input
            .trim_start_matches(|Character: char| {
                (Character.is_whitespace() && Character != '\u{0085}') || Character == '\u{feff}'
            })
            .len()
}
/// Splits a draft into its text and the skill it invokes. The Session's
/// catalog comes from its snapshot; until one is loaded no skill is offered.
pub fn Input(
    mut Text: String,
    Snapshot: Option<&Value>,
) -> Result<(String, Option<SkillInvocation>)> {
    let Start = Leading(&Text);
    if Text[Start..].starts_with("//") {
        Text.remove(Start);
        return Ok((Text, None));
    }
    if !Text[Start..].starts_with('/') {
        return Ok((Text, None));
    }
    let Selector = ParseSkillCommand(&Text).ok_or_else(|| {
        Failure::New(
            "Skill.Command",
            "Invalid skill command; use // for literal text",
        )
    })?;
    let Invocable = Snapshot.is_some_and(|Snapshot| {
        let Skill = &Snapshot["ConfigSnapshot"]["SkillDefinitions"][&Selector.Skill];
        Skill.is_object() && Skill["UserInvocable"] != false
    });
    if !Invocable {
        return Err(Failure::New(
            "Skill.NotFound",
            "Skill is not available for user invocation in this Session",
        ));
    }
    Ok((Text, Some(Selector)))
}
pub fn Draft(Input: &str, Skill: Option<&SkillInvocation>) -> String {
    let mut Text = Input.to_owned();
    let Start = Leading(&Text);
    if Skill.is_none() && Text[Start..].starts_with('/') {
        Text.insert(Start, '/');
    }
    Text
}
