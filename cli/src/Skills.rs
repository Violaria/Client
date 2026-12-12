//! Client command intent; the Host authoritatively checks the frozen Session catalog.
use crate::{Locale, Transport::Result};
pub use ArmillaryClientCore::SkillInput::{Draft, Input};
use serde_json::Value;
pub fn Format(Snapshot: Option<&Value>, Locale: &Locale) -> Result<String> {
    Ok(crate::Views::Resources::Skills(Snapshot, Locale, None)?.Unstyled())
}
#[cfg(test)]
mod Tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn LiteralRoundtripAndUserModelVisibilityAreIndependent() {
        let Snapshot = json!({"ConfigSnapshot":{"SkillDefinitions":{"review":{"DisableModelInvocation":true},"Model":{"UserInvocable":false}}}});
        for Raw in ["/review  a b", " \u{feff}/review \"a b\" "] {
            let (Text, Skill) = Input(Raw.into(), Some(&Snapshot)).unwrap();
            assert_eq!(Draft(&Text, Skill.as_ref()), Raw);
            assert!(Skill.is_some());
        }
        for Raw in ["//review", "  //tmp/file", "///review"] {
            let (Text, Skill) = Input(Raw.into(), Some(&Snapshot)).unwrap();
            assert!(Skill.is_none());
            assert_eq!(Draft(&Text, None), Raw);
        }
        for Raw in ["/Model", "/Unknown", "/tmp/file"] {
            assert!(Input(Raw.into(), Some(&Snapshot)).is_err());
        }
        // Without a snapshot plain text passes and no skill is offered.
        assert!(Input("Plain".into(), None).unwrap().1.is_none());
        assert_eq!(
            Input("/review".into(), None).unwrap_err().Code,
            "Skill.NotFound"
        );
    }
}
