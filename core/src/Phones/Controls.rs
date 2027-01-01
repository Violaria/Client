//! Only local controls are actionable. Optional readouts carry inert public data.
use super::*;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Controls {
    Activity: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    Readouts: Vec<Profile>,
    Elements: Vec<Element>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    Inputs: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    Back: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) Display: Option<Display>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    Prompts: Option<Prompts>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Prompts {
    Verification: Vec<String>,
    Loading: Vec<String>,
}
impl Prompts {
    fn Valid(&self) -> bool {
        let mut Seen = BTreeSet::new();
        (1..=24).contains(&self.Verification.len())
            && self.Loading.len() <= 12
            && self
                .Verification
                .iter()
                .chain(self.Loading.iter())
                .all(|Text| {
                    Printable(Text)
                        && Text.trim() == Text
                        && (2..=96).contains(&Text.len())
                        && Seen.insert(Text.to_lowercase())
                })
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Display {
    pub(super) Socket: PathBuf,
    #[serde(default = "FullScreen")]
    pub(super) Areas: Vec<Area>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Area {
    #[serde(default)]
    Activity: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) Excluded: Vec<[u16; 4]>,
    Left: u16,
    Top: u16,
    Right: u16,
    Bottom: u16,
}
fn FullScreen() -> Vec<Area> {
    vec![Area {
        Activity: String::new(),
        Left: 0,
        Top: 0,
        Right: 1000,
        Bottom: 1000,
        Excluded: vec![],
    }]
}
impl Area {
    pub(super) fn Size(&self, Width: u64, Height: u64) -> (u64, u64) {
        (
            Width * u64::from(self.Right) / 1000 - Width * u64::from(self.Left) / 1000,
            Height * u64::from(self.Bottom) / 1000 - Height * u64::from(self.Top) / 1000,
        )
    }
}
impl Display {
    fn Valid(&self) -> bool {
        let mut Seen = BTreeSet::new();
        self.Socket.is_absolute()
            && (1..=16).contains(&self.Areas.len())
            && self.Areas.iter().all(|A| {
                Seen.insert(&A.Activity)
                    && (!A.Activity.is_empty() || self.Areas.len() == 1)
                    && A.Excluded.len() <= 32
                    && A.Excluded
                        .iter()
                        .all(|&[L, T, R, B]| L < R && T < B && R <= 1000 && B <= 1000)
                    && A.Activity.len() <= 192
                    && A.Activity
                        .bytes()
                        .all(|B| B.is_ascii_alphanumeric() || b"._$".contains(&B))
                    && A.Left < A.Right
                    && A.Right <= 1000
                    && A.Top < A.Bottom
                    && A.Bottom <= 1000
            })
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Element {
    Id: String,
    Label: String,
    Role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    Caption: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    Activity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ParentId: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    Activity: String,
    Anchors: Vec<String>,
    Fields: Vec<Field>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Field {
    Name: String,
    Pattern: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    Id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    Following: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    Adjacent: Option<String>,
}

impl Profile {
    fn Valid(&self) -> bool {
        !self.Activity.is_empty()
            && self.Activity.len() <= 192
            && self
                .Activity
                .bytes()
                .all(|B| B.is_ascii_alphanumeric() || b"._$".contains(&B))
            && (1..=6).contains(&self.Anchors.len())
            && self.Anchors.iter().all(|T| Printable(T))
            && (1..=24).contains(&self.Fields.len())
            && self.Fields.iter().all(|F| {
                F.Name.len() <= 48
                    && F.Name
                        .as_bytes()
                        .first()
                        .is_some_and(u8::is_ascii_alphabetic)
                    && F.Name
                        .bytes()
                        .all(|B| B.is_ascii_alphanumeric() || B == b'_')
                    && Printable(&F.Pattern)
                    && [&F.Id, &F.Following, &F.Adjacent]
                        .iter()
                        .all(|S| S.as_ref().is_none_or(|T| Printable(T)))
            })
    }
}
fn Printable(Text: &str) -> bool {
    !Text.is_empty()
        && Text.len() <= 256
        && !Text
            .chars()
            .any(|C| C.is_control() || matches!(C, '\u{2028}' | '\u{2029}'))
}
impl Controls {
    pub(super) fn Prompts(&self, Command: &mut Value) {
        if let Some(Policy) = &self.Prompts {
            Command["Prompts"] = json!(Policy);
        }
    }
    pub(super) fn Check(&self, App: &PhoneApplication) -> Result<()> {
        use ArmillaryProtocol::PhoneAction::{Input, Key, Observe, Swipe, Tap};
        if self.Prompts.as_ref().is_some_and(|P| {
            !P.Valid() || serde_json::to_vec(self).map_or(true, |B| B.len() > 18000)
        }) {
            return Err(Invalid());
        }
        let Visual = self.Display.is_some();
        if self
            .Display
            .as_ref()
            .is_some_and(|D| !D.Valid() || !App.Actions.contains(&Observe))
        {
            return Err(Invalid());
        }
        if !self.Readouts.is_empty()
            && ((!App.Actions.contains(&Observe)
                || App.Actions.iter().any(|A| {
                    !matches!(A, Observe | Tap) && !(Visual && matches!(A, Swipe | Input | Key))
                }))
                || (!Visual && App.Actions.contains(&Tap) != self.HasPageButtons())
                || self.Readouts.len() > 8
                || self.Readouts.iter().any(|P| !P.Valid())
                || serde_json::to_vec(self).map_err(|_| Invalid())?.len() > 18000)
        {
            return Err(Invalid());
        }
        let mut Labels = BTreeSet::new();
        let mut Ids = BTreeSet::new();
        if self.Activity.is_empty()
            || self.Activity.len() > 192
            || !self
                .Activity
                .bytes()
                .all(|B| B.is_ascii_alphanumeric() || b"._$".contains(&B))
            || (!Visual && self.Elements.is_empty())
            || self.Elements.len() > 64
            || self.Inputs.len() > 16
            || self
                .Inputs
                .iter()
                .any(|(Id, Text)| Uuid::parse_str(Id).is_err() || !Printable(Text))
            || (!Visual
                && App.Actions.contains(&ArmillaryProtocol::PhoneAction::Key)
                && !self
                    .Elements
                    .iter()
                    .any(|E| E.Role == "Button" && self.Back.as_ref() == Some(&E.Label)))
            || (!Visual
                && App.Actions.contains(&ArmillaryProtocol::PhoneAction::Input)
                && (self.Inputs.is_empty() || !self.Elements.iter().any(|E| E.Role == "Field")))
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
                || E.Activity.as_ref().is_some_and(|A| {
                    E.Role != "Button" || !self.Readouts.iter().any(|P| &P.Activity == A)
                })
                || E.ParentId.as_ref().is_some_and(|Id| {
                    E.Activity.is_none()
                        || Id.is_empty()
                        || Id.len() > 128
                        || !Id.bytes().all(|B| B.is_ascii_alphanumeric() || B == b'_')
                })
                || (self.HasPageButtons() && E.Role == "Button" && E.Activity.is_none())
            {
                return Err(Invalid());
            }
        }
        Ok(())
    }
    fn HasPageButtons(&self) -> bool {
        self.Elements.iter().any(|E| E.Activity.is_some())
    }
    pub(super) fn Prepare(&self, Package: &str, Command: &mut Value) -> Result<()> {
        Command["Package"] = json!(Package);
        Command["Activity"] = json!(self.Activity);
        Command["Elements"] = json!(self.Elements);
        if !self.Readouts.is_empty() {
            if Command["Action"] != "Observe"
                && !(self.HasPageButtons() && Command["Action"] == "Tap")
            {
                return Err(Invalid());
            }
            Command["Readouts"] = json!(self.Readouts);
        }
        if Command["Action"] == "Key" {
            Command["Back"] = json!(self.Back.as_ref().ok_or_else(Invalid)?);
        }
        if Command["Action"] == "Input" {
            let Id = Command["ContentId"].as_str().ok_or_else(Invalid)?;
            Command["Input"] = json!(self.Inputs.get(Id).ok_or_else(Invalid)?);
        }
        Ok(())
    }
    pub(super) fn Readout(&self, Item: &Value) -> Result<(String, String)> {
        let Index = |Key: &str| {
            Item[Key]
                .as_u64()
                .and_then(|N| usize::try_from(N).ok())
                .ok_or_else(Invalid)
        };
        let Profile = self.Readouts.get(Index("Profile")?).ok_or_else(Invalid)?;
        let Field = Profile.Fields.get(Index("Field")?).ok_or_else(Invalid)?;
        let Text = Item["Value"]
            .as_str()
            .filter(|T| Printable(T) && T.len() <= 192 && T.chars().count() <= 64)
            .ok_or_else(Invalid)?;
        if Item["Enabled"] != false || Item["Role"] != "Readout" {
            return Err(Invalid());
        }
        Ok((format!("Readout.{}", Field.Name), Text.to_owned()))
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
    fn LocalPromptsAreBoundedAndDisjoint() {
        let mut P = Prompts {
            Verification: vec!["Confirm identity".into(), "安全验证".into()],
            Loading: vec!["Loading".into()],
        };
        assert!(P.Valid());
        P.Loading.push("confirm IDENTITY".into());
        assert!(!P.Valid());
        P.Loading = vec!["  ".into()];
        assert!(!P.Valid());
    }
    #[test]
    fn ReadoutProfilesOnlyAcceptObservations() {
        let Config:Controls=serde_json::from_value(json!({"Activity":"example.Main","Elements":[{"Id":"nav","Label":"Tab","Role":"Text"}],"Readouts":[{"Activity":"example.Products","Anchors":["Products"],"Fields":[{"Name":"Price","Pattern":"£[0-9]+"}]}]})).unwrap();
        for (Actions, Valid) in [
            (json!(["Observe"]), true),
            (json!(["Observe", "Tap"]), false),
        ] {
            let App =
                serde_json::from_value(json!({"Package":"org.example","Actions":Actions})).unwrap();
            assert_eq!(Config.Check(&App).is_ok(), Valid);
        }
        let mut Item = json!({"Role":"Readout","Enabled":false,"Profile":0,"Field":0,"Name":"Injected","Value":"£15"});
        assert_eq!(
            Config.Readout(&Item).unwrap(),
            ("Readout.Price".into(), "£15".into())
        );
        Item["Field"] = json!(99);
        assert!(Config.Readout(&Item).is_err());
        assert!(
            Config
                .Prepare("org.example", &mut json!({"Action":"Tap"}))
                .is_err()
        );
    }
    #[test]
    fn PageButtonsRequireASeparateGrantAndMatchedActivity() {
        let mut Config: Controls=serde_json::from_value(json!({"Activity":"org.example.Main","Elements":[{"Id":"icon","Label":"Next","Role":"Button","Caption":"Next","Activity":"org.example.List","ParentId":"row"}],"Readouts":[{"Activity":"org.example.List","Anchors":["List"],"Fields":[{"Name":"Title","Pattern":"[A-Z]+"}]}]})).unwrap();
        let App = |Actions: Value| {
            serde_json::from_value(json!({"Package":"org.example","Actions":Actions})).unwrap()
        };
        let Allowed = App(json!(["Observe", "Tap"]));
        Config.Check(&Allowed).unwrap();
        for Actions in [
            json!(["Observe"]),
            json!(["Tap"]),
            json!(["Observe", "Tap", "Input"]),
        ] {
            assert!(Config.Check(&App(Actions)).is_err());
        }
        let mut Tap = json!({"Action":"Tap","Target":0});
        Config.Prepare("org.example", &mut Tap).unwrap();
        assert_eq!(Tap["Elements"][0]["ParentId"], "row");
        assert!(
            Config
                .Prepare("org.example", &mut json!({"Action":"Input"}))
                .is_err()
        );
        Config.Elements[0].Activity = Some("org.example.Unknown".into());
        assert!(Config.Check(&Allowed).is_err());
        Config.Elements[0].Activity = None;
        assert!(Config.Check(&Allowed).is_err());
    }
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

#[cfg(test)]
mod DisplayTests {
    use super::*;
    #[test]
    fn DefaultViewportAndExclusionsAreBounded() {
        let Path = std::env::temp_dir().join("sample.sock");
        let Base: Display = serde_json::from_value(serde_json::json!({"Socket":Path})).unwrap();
        assert!(Base.Valid());
        assert_eq!(Base.Areas[0].Size(216, 321), (216, 321));
        let mut A = Base.clone();
        A.Areas[0].Excluded = vec![[100, 200, 300, 400]];
        assert!(A.Valid());
        A.Areas[0].Excluded[0][2] = 1001;
        assert!(!A.Valid());
        let mut Ambiguous = Base.clone();
        Ambiguous.Areas.extend(Base.Areas);
        assert!(!Ambiguous.Valid());
    }
}
