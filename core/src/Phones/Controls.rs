//! Local static selectors only. No model text, Android text or arbitrary
//! coordinates are accepted as a selector or forwarded as a label.
use super::*;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Controls {
    Activity: String,
    Elements: Vec<Element>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    Inputs: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    Back: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Element {
    Id: String,
    Label: String,
    Role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    Caption: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    Capture: bool,
}

fn Printable(Text: &str) -> bool {
    !Text.is_empty()
        && Text.len() <= 256
        && !Text
            .chars()
            .any(|C| C.is_control() || matches!(C, '\u{2028}' | '\u{2029}'))
}
impl Controls {
    pub(super) fn Check(&self, App: &PhoneApplication) -> Result<()> {
        let mut Labels = BTreeSet::new();
        let mut Ids = BTreeSet::new();
        if self.Activity.is_empty()
            || self.Activity.len() > 192
            || !self
                .Activity
                .bytes()
                .all(|B| B.is_ascii_alphanumeric() || b"._$".contains(&B))
            || !(1..=64).contains(&self.Elements.len())
            || self.Inputs.len() > 16
            || self
                .Inputs
                .iter()
                .any(|(Id, Text)| Uuid::parse_str(Id).is_err() || !Printable(Text))
            || (App.Actions.contains(&ArmillaryProtocol::PhoneAction::Key)
                && !self
                    .Elements
                    .iter()
                    .any(|E| E.Role == "Button" && self.Back.as_ref() == Some(&E.Label)))
            || (App.Actions.contains(&ArmillaryProtocol::PhoneAction::Input)
                && (self.Inputs.is_empty() || !self.Elements.iter().any(|E| E.Role == "Field")))
            || (App
                .Actions
                .contains(&ArmillaryProtocol::PhoneAction::Screenshot)
                && !self.Elements.iter().any(|E| E.Capture))
        {
            return Err(Invalid());
        }
        for E in &self.Elements {
            if !Labels.insert(&E.Label)
                || !Ids.insert(&E.Id)
                || E.Id.is_empty()
                || E.Id.len() > 128
                || !E.Id.bytes().all(|B| B.is_ascii_alphanumeric() || B == b'_')
                || E.Label.len() > 48
                || !E
                    .Label
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphabetic)
                || !E
                    .Label
                    .bytes()
                    .all(|B| B.is_ascii_alphanumeric() || B == b'_')
                || !matches!(E.Role.as_str(), "Button" | "List" | "Field" | "Text")
                || E.Caption.as_ref().is_some_and(|C| !Printable(C))
                || (E.Role == "Button" && E.Caption.is_none())
                || (E.Capture && E.Role != "Button")
            {
                return Err(Invalid());
            }
        }
        Ok(())
    }
    pub(super) fn Prepare(&self, Package: &str, Command: &mut Value) -> Result<()> {
        Command["Package"] = json!(Package);
        Command["Activity"] = json!(self.Activity);
        Command["Elements"] = json!(self.Elements);
        if Command["Action"] == "Key" {
            Command["Back"] = json!(self.Back.as_ref().ok_or_else(Invalid)?);
        }
        if Command["Action"] == "Input" {
            let Id = Command["ContentId"].as_str().ok_or_else(Invalid)?;
            Command["Input"] = json!(self.Inputs.get(Id).ok_or_else(Invalid)?);
        }
        Ok(())
    }
    pub(super) fn Label(&self, Item: &Value) -> Result<String> {
        let I = Item["Index"]
            .as_u64()
            .and_then(|N| usize::try_from(N).ok())
            .ok_or_else(Invalid)?;
        let E = self.Elements.get(I).ok_or_else(Invalid)?;
        if Item["Role"] != E.Role {
            return Err(Invalid());
        }
        Ok(E.Label.clone())
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn PublicAliasesAndPresetInputsComeOnlyFromLocalPolicy() {
        let mut Config:Controls=serde_json::from_value(json!({"Activity":"org.example.Main","Elements":[{"Id":"clock","Label":"WorldClock","Role":"Button","Caption":"Clock"}]})).unwrap();
        let App: PhoneApplication =
            serde_json::from_value(json!({"Package":"org.example","Actions":["Tap","Observe"]}))
                .unwrap();
        Config.Check(&App).unwrap();
        assert_eq!(
            Config
                .Label(&json!({"Role":"Button","Index":0,"Label":"private"}))
                .unwrap(),
            "WorldClock"
        );
        assert!(Config.Label(&json!({"Role":"Text","Index":0})).is_err());
        assert!(
            Config
                .Prepare(
                    "org.example",
                    &mut json!({"Action":"Input","ContentId":"unknown"})
                )
                .is_err()
        );
        Config.Elements.push(Config.Elements[0].clone());
        assert!(Config.Check(&App).is_err());
    }
}
