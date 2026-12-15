pub(super) use ArmillaryClientCore::ClientSettings::{LoadSettings, Settings, UpdateSettings};
#[cfg(test)]
use ArmillaryClientCore::ClientSettings::{ReadSettings, WriteSettings};
pub(super) trait StageSelection {
    fn StageElementsKeptAway(&self) -> Vec<crate::Sky::StageRendering::Element>;
}
impl StageSelection for Settings {
    /// The elements kept off the stage. Settings that were read name only elements there are.
    fn StageElementsKeptAway(&self) -> Vec<crate::Sky::StageRendering::Element> {
        self.StageWithout
            .iter()
            .filter_map(|Name| crate::Sky::StageRendering::Element::Named(Name))
            .collect()
    }
}
pub(super) use ArmillaryClientCore::Profile::KeyPath;
pub(crate) use ArmillaryClientCore::Profile::{ConfigHome, StateHome};
pub(super) fn SelectedLanguage(Args: &[String], Settings: &Settings) -> String {
    for (Index, Arg) in Args.iter().enumerate() {
        if Arg == "--Lang" {
            if let Some(Value) = Args.get(Index + 1) {
                return Value.clone();
            }
        } else if let Some(Value) = Arg.strip_prefix("--Lang=") {
            return Value.into();
        }
    }
    // No language named anywhere selects the registry's default.
    match Settings.Language.clone().or_else(|| {
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .find_map(|Key| std::env::var(Key).ok().filter(|Value| !Value.is_empty()))
    }) {
        Some(Explicit) => Explicit,
        // Use the application language when the environment has no preference.
        None => crate::Registry::DefaultLanguage.into(),
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn PreviousProfileKeepsItsSessionKeys() {
        let Directory = tempfile::tempdir().unwrap();
        let Profile = Directory.path().join("client.json");
        let Old = br#"{"language":"la","selectedSessions":{"myHost":"mySession"}}"#;
        std::fs::write(&Profile, Old).unwrap();
        let Loaded = ReadSettings(&Profile).unwrap();
        WriteSettings(&Profile, &Loaded).unwrap();
        let Saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&Profile).unwrap()).unwrap();
        assert_eq!(Saved["Language"], "la");
        assert_eq!(Saved["SelectedSessions"]["myHost"], "mySession");
        assert!(Saved.get("selectedSessions").is_none());
        std::fs::write(&Profile, br#"{"server":"old","Server":"new"}"#).unwrap();
        assert!(ReadSettings(&Profile).is_err());
    }
    #[test]
    fn CorruptSettingsAreAFaultAndAbsentSettingsAreInitial() {
        let Directory = tempfile::tempdir().unwrap();
        let Path = Directory.path().join("armillary").join("client.json");
        assert!(ReadSettings(&Path).unwrap().Language.is_none());
        let Settings = Settings {
            Language: Some("la".into()),
            ..Settings::default()
        };
        WriteSettings(&Path, &Settings).unwrap();
        assert_eq!(ReadSettings(&Path).unwrap().Language.as_deref(), Some("la"));
        std::fs::write(&Path, b"{\"Language\":").unwrap();
        let Error = ReadSettings(&Path).err().unwrap();
        assert_eq!(Error.Code, "File.SettingsInvalid");
        assert!(Error.Details.contains("client.json"));
    }
    #[test]
    fn TheElementsKeptOffTheStageAreSavedByNameAndAnUnknownNameIsAFault() {
        use crate::Sky::StageRendering::Element;
        let Directory = tempfile::tempdir().unwrap();
        let Path = Directory.path().join("armillary").join("client.json");
        WriteSettings(&Path, &Settings::default()).unwrap();
        let Written = std::fs::read_to_string(&Path).unwrap();
        assert!(!Written.contains("StageWithout"));
        let Settings = Settings {
            StageWithout: vec!["Tree".into(), "Ufo".into()],
            ..Settings::default()
        };
        WriteSettings(&Path, &Settings).unwrap();
        let Kept = ReadSettings(&Path).unwrap().StageElementsKeptAway();
        assert_eq!(Kept, [Element::Tree, Element::Ufo]);
        // An element that left the cast is skipped; a name that never was one is refused.
        std::fs::write(&Path, br#"{"StageWithout":["Pianist","Owl"]}"#).unwrap();
        let Kept = ReadSettings(&Path).unwrap().StageElementsKeptAway();
        assert_eq!(Kept, [Element::Owl]);
        std::fs::write(&Path, br#"{"StageWithout":["moon"]}"#).unwrap();
        let Error = ReadSettings(&Path).err().unwrap();
        assert_eq!(Error.Code, "File.SettingsInvalid");
        assert!(Error.Details.contains("moon"));
    }
    #[test]
    fn StageLimitsDefaultAndRejectAnOutOfRangeSetting() {
        use crate::Sky::StageRendering::Limits;
        let Directory = tempfile::tempdir().unwrap();
        let Path = Directory.path().join("client.json");
        assert_eq!(ReadSettings(&Path).unwrap().StageLimits, Limits::default());
        let Settings = Settings {
            StageLimits: Limits {
                MaxObjects: 0,
                EmptyPercent: 80,
            },
            ..Settings::default()
        };
        WriteSettings(&Path, &Settings).unwrap();
        assert_eq!(
            ReadSettings(&Path).unwrap().StageLimits,
            Settings.StageLimits
        );
        for Outside in [
            r#"{"StageLimits":{"MaxObjects":3}}"#,
            r#"{"StageLimits":{"EmptyPercent":101}}"#,
        ] {
            std::fs::write(&Path, Outside).unwrap();
            let Fault = ReadSettings(&Path).err().unwrap();
            assert_eq!(Fault.Code, "File.SettingsInvalid");
            assert!(Fault.Details.contains("StageLimits"));
        }
    }
    #[test]
    fn TheObservingLocationIsKeptWhenSavedAndAPlaceOffTheEarthIsAFault() {
        let Directory = tempfile::tempdir().unwrap();
        let Path = Directory.path().join("armillary").join("client.json");
        // Settings that name no location hold none, and are written without one.
        WriteSettings(&Path, &Settings::default()).unwrap();
        assert!(!std::fs::read_to_string(&Path).unwrap().contains("Location"));
        assert_eq!(ReadSettings(&Path).unwrap().Location, None);
        let Sydney = crate::Sky::Location {
            Latitude: -33.9,
            Longitude: 151.2,
        };
        let Settings = Settings {
            Language: Some("la".into()),
            Location: Some(Sydney),
            ..Settings::default()
        };
        WriteSettings(&Path, &Settings).unwrap();
        let Read = ReadSettings(&Path).unwrap();
        assert_eq!(Read.Location, Some(Sydney));
        assert_eq!(Read.Language.as_deref(), Some("la"));
        for Invalid in [
            r#"{"location":{"latitude":91,"longitude":0}}"#,
            r#"{"location":{"latitude":0,"longitude":-180.5}}"#,
            r#"{"location":{"latitude":46.2}}"#,
            r#"{"location":{"latitude":46.2,"longitude":6.15,"height":400}}"#,
        ] {
            std::fs::write(&Path, Invalid).unwrap();
            let Error = ReadSettings(&Path).err().unwrap();
            assert_eq!(Error.Code, "File.SettingsInvalid", "{Invalid}");
        }
    }
}
