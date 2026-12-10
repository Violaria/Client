pub(super) use ArmillaryClient::ClientSettings::{
    LoadSettings as loadSettings, UpdateSettings, Settings,
};
#[cfg(test)]
use ArmillaryClient::ClientSettings::{
    ReadSettings as readSettings, WriteSettings as writeSettings,
};
pub(super) trait StageSelection {
    fn stageElementsKeptAway(&self) -> Vec<crate::Sky::StageRendering::Element>;
}
impl StageSelection for Settings {
    /// The elements kept off the stage. Settings that were read name only elements there are.
    fn stageElementsKeptAway(&self) -> Vec<crate::Sky::StageRendering::Element> {
        self.StageWithout
            .iter()
            .filter_map(|name| crate::Sky::StageRendering::Element::named(name))
            .collect()
    }
}
pub(crate) use ArmillaryClient::Profile::{ConfigHome as configHome, StateHome as stateHome};
pub(super) use ArmillaryClient::Profile::{
    KeyPath as keyPath, RemoveKey as removeKey, StoreKey as storeKey,
};
pub(super) fn selectedLanguage(args: &[String], settings: &Settings) -> String {
    for (index, arg) in args.iter().enumerate() {
        if arg == "--lang" {
            if let Some(value) = args.get(index + 1) {
                return value.clone();
            }
        } else if let Some(value) = arg.strip_prefix("--lang=") {
            return value.into();
        }
    }
    // No language named anywhere selects the registry's default.
    settings
        .Language
        .clone()
        .or_else(|| {
            ["LC_ALL", "LC_MESSAGES", "LANG"]
                .iter()
                .find_map(|key| std::env::var(key).ok().filter(|value| !value.is_empty()))
        })
        .unwrap_or_else(|| crate::Registry::DEFAULT_LANGUAGE.into())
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
        let Loaded = readSettings(&Profile).unwrap();
        writeSettings(&Profile, &Loaded).unwrap();
        let Saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&Profile).unwrap()).unwrap();
        assert_eq!(Saved["Language"], "la");
        assert_eq!(Saved["SelectedSessions"]["myHost"], "mySession");
        assert!(Saved.get("selectedSessions").is_none());
        std::fs::write(&Profile, br#"{"server":"old","Server":"new"}"#).unwrap();
        assert!(readSettings(&Profile).is_err());
    }
    #[test]
    fn corruptSettingsAreAFaultAndAbsentSettingsAreInitial() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("armillary").join("client.json");
        assert!(readSettings(&path).unwrap().Language.is_none());
        let settings = Settings {
            Language: Some("la".into()),
            ..Settings::default()
        };
        writeSettings(&path, &settings).unwrap();
        assert_eq!(readSettings(&path).unwrap().Language.as_deref(), Some("la"));
        std::fs::write(&path, b"{\"language\":").unwrap();
        let error = readSettings(&path).err().unwrap();
        assert_eq!(error.code, "file.settingsInvalid");
        assert!(error.details.contains("client.json"));
    }
    #[test]
    fn theElementsKeptOffTheStageAreSavedByNameAndAnUnknownNameIsAFault() {
        use crate::Sky::StageRendering::Element;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("armillary").join("client.json");
        writeSettings(&path, &Settings::default()).unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(!written.contains("StageWithout"));
        let settings = Settings {
            StageWithout: vec!["tree".into(), "ufo".into()],
            ..Settings::default()
        };
        writeSettings(&path, &settings).unwrap();
        let kept = readSettings(&path).unwrap().stageElementsKeptAway();
        assert_eq!(kept, [Element::Tree, Element::Ufo]);
        // An element that left the cast is skipped; a name that never was one is refused.
        std::fs::write(&path, br#"{"stageWithout":["pianist","owl"]}"#).unwrap();
        let kept = readSettings(&path).unwrap().stageElementsKeptAway();
        assert_eq!(kept, [Element::Owl]);
        std::fs::write(&path, br#"{"stageWithout":["moon"]}"#).unwrap();
        let error = readSettings(&path).err().unwrap();
        assert_eq!(error.code, "file.settingsInvalid");
        assert!(error.details.contains("moon"));
    }
    #[test]
    fn stageLimitsDefaultAndRejectAnOutOfRangeSetting() {
        use crate::Sky::StageRendering::Limits;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("client.json");
        assert_eq!(readSettings(&path).unwrap().StageLimits, Limits::default());
        let settings = Settings {
            StageLimits: Limits {
                maxObjects: 0,
                emptyPercent: 80,
            },
            ..Settings::default()
        };
        writeSettings(&path, &settings).unwrap();
        assert_eq!(
            readSettings(&path).unwrap().StageLimits,
            settings.StageLimits
        );
        for outside in [
            r#"{"stageLimits":{"maxObjects":3}}"#,
            r#"{"stageLimits":{"emptyPercent":101}}"#,
        ] {
            std::fs::write(&path, outside).unwrap();
            let fault = readSettings(&path).err().unwrap();
            assert_eq!(fault.code, "file.settingsInvalid");
            assert!(fault.details.contains("StageLimits"));
        }
    }
    #[test]
    fn theObservingLocationIsKeptWhenSavedAndAPlaceOffTheEarthIsAFault() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("armillary").join("client.json");
        // Settings that name no location hold none, and are written without one.
        writeSettings(&path, &Settings::default()).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("Location"));
        assert_eq!(readSettings(&path).unwrap().Location, None);
        let sydney = crate::Sky::Location {
            latitude: -33.9,
            longitude: 151.2,
        };
        let settings = Settings {
            Language: Some("la".into()),
            Location: Some(sydney),
            ..Settings::default()
        };
        writeSettings(&path, &settings).unwrap();
        let read = readSettings(&path).unwrap();
        assert_eq!(read.Location, Some(sydney));
        assert_eq!(read.Language.as_deref(), Some("la"));
        for invalid in [
            r#"{"location":{"latitude":91,"longitude":0}}"#,
            r#"{"location":{"latitude":0,"longitude":-180.5}}"#,
            r#"{"location":{"latitude":46.2}}"#,
            r#"{"location":{"latitude":46.2,"longitude":6.15,"height":400}}"#,
        ] {
            std::fs::write(&path, invalid).unwrap();
            let error = readSettings(&path).err().unwrap();
            assert_eq!(error.code, "file.settingsInvalid", "{invalid}");
        }
    }
}
