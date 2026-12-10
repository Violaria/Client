//! Client command intent; the Host authoritatively checks the frozen Session catalog.
use crate::{
    Locale,
    Transport::Result,
};
pub use ArmillaryClient::SkillInput::{draft,input};
use serde_json::Value;
pub fn format(snapshot: Option<&Value>, locale: &Locale) -> Result<String> {
    Ok(crate::Views::Resources::skills(snapshot, locale, None)?.unstyled())
}
#[cfg(test)]
mod Tests {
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
