//! Client command intent; the Host authoritatively checks the frozen Session catalog.
use crate::{
    Locale,
    transport::{Failure, Result},
};
use armillaryProtocol::{SkillInvocation, parseSkillCommand};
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
    let selector = parseSkillCommand(&text).ok_or_else(|| {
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
pub fn format(snapshot: Option<&Value>, locale: &Locale) -> Result<String> {
    Ok(crate::views::resources::skills(snapshot, locale, None)?.unstyled())
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn literalRoundtripAndUserModelVisibilityAreIndependent() {
        let snapshot = json!({"configSnapshot":{"skillDefinitions":{"review":{"disableModelInvocation":true},"model":{"userInvocable":false}}}});
        for raw in ["/review  a b", " \u{feff}/review \"a b\" "] {
            let (text, skill) = input(raw.into(), Some(&snapshot)).unwrap();
            assert_eq!(draft(&text, skill.as_ref()), raw);
            assert!(skill.is_some());
        }
        for raw in ["//review", "  //tmp/file", "///review"] {
            let (text, skill) = input(raw.into(), Some(&snapshot)).unwrap();
            assert!(skill.is_none());
            assert_eq!(draft(&text, None), raw);
        }
        for raw in ["/model", "/unknown", "/tmp/file"] {
            assert!(input(raw.into(), Some(&snapshot)).is_err());
        }
        // Without a snapshot plain text passes and no skill is offered.
        assert!(input("plain".into(), None).unwrap().1.is_none());
        assert_eq!(
            input("/review".into(), None).unwrap_err().code,
            "skill.notFound"
        );
    }
}
