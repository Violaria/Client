use crate::transport::{Failure, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Settings {
    pub(super) language: Option<String>,
    pub(super) sessionId: Option<String>,
    #[serde(default)]
    pub(super) selectedSessions: BTreeMap<String, String>,
    /// Where the sky clock is observed from; a client that saved none uses its default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) location: Option<crate::sky::Location>,
    /// The names of the elements kept off the stage in front of the sky clock.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) stageWithout: Vec<String>,
    #[serde(default, skip_serializing_if = "crate::sky::stage::Limits::isDefault")]
    pub(super) stageLimits: crate::sky::stage::Limits,
    /// The approval mode new Sessions start in: `ask` or `approveAll`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) approvalMode: Option<armillaryProtocol::ApprovalMode>,
    /// The server the stored key belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) server: Option<String>,
    /// The model of project conversations, as chosen last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) projectModel: Option<String>,
    /// Whether a client that stays open updates itself; a client that saved none does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) automaticUpdate: Option<bool>,
    /// The enterprise identity for signing in to MCP servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) mcpIdentity: Option<crate::app::identity::Identity>,
    /// The operator's rules for approving actions in their place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) autoMode: Option<crate::app::dispatch::projectAuto::Rules>,
}
impl Settings {
    /// The elements kept off the stage. Settings that were read name only elements there are.
    pub(super) fn stageElementsKeptAway(&self) -> Vec<crate::sky::stage::Element> {
        self.stageWithout
            .iter()
            .filter_map(|name| crate::sky::stage::Element::named(name))
            .collect()
    }
}
pub(super) fn settingsPath() -> Result<PathBuf> {
    Ok(baseDirectory("XDG_CONFIG_HOME", ".config")?
        .join("armillary")
        .join("client.json"))
}
/// The directory of this client's configuration, with the operator's skills and plugins.
pub(crate) fn configHome() -> Result<PathBuf> {
    Ok(baseDirectory("XDG_CONFIG_HOME", ".config")?.join("armillary"))
}
/// The file this client keeps its key in.
pub(super) fn keyPath() -> Result<PathBuf> {
    Ok(baseDirectory("XDG_CONFIG_HOME", ".config")?
        .join("armillary")
        .join("key"))
}
/// Replaces the key file with `key`, readable by its owner only.
pub(super) fn storeKey(path: &Path, key: &str) -> Result<()> {
    use std::io::Write;
    let fail = |error: std::io::Error| Failure::new("file.key", error.to_string());
    let parent = path
        .parent()
        .ok_or_else(|| Failure::new("file.key", "Key file has no directory"))?;
    std::fs::create_dir_all(parent).map_err(fail)?;
    let staged = parent.join(format!(".key-{}", uuid::Uuid::new_v4()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&staged).map_err(fail)?;
    let written = file
        .write_all(format!("{key}\n").as_bytes())
        .and_then(|()| file.sync_all())
        .and_then(|()| std::fs::rename(&staged, path));
    if let Err(error) = written {
        // The staged copy is the only one this attempt made.
        std::fs::remove_file(&staged).map_err(fail)?;
        return Err(fail(error));
    }
    Ok(())
}
/// Removes the key file; an absent file is already removed.
pub(super) fn removeKey(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(Failure::new("file.key", error.to_string()))
        }
        _ => Ok(()),
    }
}
/// The directory of this client's durable state.
pub(crate) fn stateHome() -> Result<PathBuf> {
    Ok(baseDirectory("XDG_STATE_HOME", ".local/state")?.join("armillary"))
}
/// An XDG base directory: the variable when set, else its standard place
/// under the home directory. Without either there is no place to name.
fn baseDirectory(variable: &str, underHome: &str) -> Result<PathBuf> {
    #[cfg(windows)]
    let named = std::env::var_os(variable).or_else(|| {
        let name = if variable == "XDG_CONFIG_HOME" {
            "APPDATA"
        } else {
            "LOCALAPPDATA"
        };
        std::env::var_os(name)
    });
    #[cfg(not(windows))]
    let named = std::env::var_os(variable);
    baseDirectoryFrom(named, std::env::var_os("HOME"), variable, underHome)
}
fn baseDirectoryFrom(
    named: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
    variable: &str,
    underHome: &str,
) -> Result<PathBuf> {
    if let Some(named) = named {
        return Ok(PathBuf::from(named));
    }
    let home = home
        .ok_or_else(|| Failure::new("file.home", format!("Neither {variable} nor HOME is set")))?;
    Ok(PathBuf::from(home).join(underHome))
}
/// Absent settings are the initial state; unreadable or invalid settings are a
/// fault, because saving over them would discard the user's selections.
pub(super) fn loadSettings() -> Result<Settings> {
    readSettings(&settingsPath()?)
}
fn readSettings(path: &Path) -> Result<Settings> {
    let invalid = |error: &dyn std::fmt::Display| {
        Failure::new(
            "file.settingsInvalid",
            format!("{}: {error}", path.display()),
        )
    };
    match std::fs::read(path) {
        Ok(bytes) => {
            let mut settings: Settings =
                serde_json::from_slice(&bytes).map_err(|error| invalid(&error))?;
            if settings
                .location
                .is_some_and(|location| !location.onEarth())
            {
                return Err(invalid(
                    &"location is not a latitude and longitude in degrees",
                ));
            }
            settings
                .stageWithout
                .retain(|name| !crate::sky::stage::Element::RETIRED.contains(&name.as_str()));
            if let Some(unknown) = settings
                .stageWithout
                .iter()
                .find(|name| crate::sky::stage::Element::named(name).is_none())
            {
                return Err(invalid(&format!(
                    "stageWithout names no element of the stage: {unknown}"
                )));
            }
            if !settings.stageLimits.valid() {
                return Err(invalid(
                    &"stageLimits is outside the ranges for maxObjects or emptyPercent",
                ));
            }
            Ok(settings)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(error) => Err(invalid(&error)),
    }
}
pub(super) fn saveSettings(settings: &Settings) -> Result<()> {
    writeSettings(&settingsPath()?, settings)
}
fn writeSettings(path: &Path, settings: &Settings) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| {
            Failure::new(
                "file.settings",
                "Could not create client settings directory",
            )
        })?;
    }
    crate::durable::replace(
        path,
        &serde_json::to_vec_pretty(settings)
            .map_err(|error| Failure::new("file.settings", error.to_string()))?,
    )
    .map_err(|_| Failure::new("file.settings", "Could not save client settings"))
}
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
        .language
        .clone()
        .or_else(|| {
            ["LC_ALL", "LC_MESSAGES", "LANG"]
                .iter()
                .find_map(|key| std::env::var(key).ok().filter(|value| !value.is_empty()))
        })
        .unwrap_or_else(|| crate::registry::DEFAULT_LANGUAGE.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn baseDirectoryWithoutItsVariableOrHomeIsAFault() {
        let named = baseDirectoryFrom(Some("/xdg".into()), None, "XDG_STATE_HOME", ".local/state");
        assert_eq!(named.unwrap(), PathBuf::from("/xdg"));
        let underHome = baseDirectoryFrom(
            None,
            Some("/home/u".into()),
            "XDG_STATE_HOME",
            ".local/state",
        );
        assert_eq!(underHome.unwrap(), PathBuf::from("/home/u/.local/state"));
        let fault = baseDirectoryFrom(None, None, "XDG_STATE_HOME", ".local/state").unwrap_err();
        assert_eq!(fault.code, "file.home");
        assert!(fault.details.contains("XDG_STATE_HOME"));
    }
    #[test]
    fn corruptSettingsAreAFaultAndAbsentSettingsAreInitial() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("armillary").join("client.json");
        assert!(readSettings(&path).unwrap().language.is_none());
        let settings = Settings {
            language: Some("la".into()),
            ..Settings::default()
        };
        writeSettings(&path, &settings).unwrap();
        assert_eq!(readSettings(&path).unwrap().language.as_deref(), Some("la"));
        std::fs::write(&path, b"{\"language\":").unwrap();
        let error = readSettings(&path).err().unwrap();
        assert_eq!(error.code, "file.settingsInvalid");
        assert!(error.details.contains("client.json"));
    }
    #[test]
    fn theElementsKeptOffTheStageAreSavedByNameAndAnUnknownNameIsAFault() {
        use crate::sky::stage::Element;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("armillary").join("client.json");
        writeSettings(&path, &Settings::default()).unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(!written.contains("stageWithout"));
        let settings = Settings {
            stageWithout: vec!["tree".into(), "ufo".into()],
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
        use crate::sky::stage::Limits;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("client.json");
        assert_eq!(readSettings(&path).unwrap().stageLimits, Limits::default());
        let settings = Settings {
            stageLimits: Limits {
                maxObjects: 0,
                emptyPercent: 80,
            },
            ..Settings::default()
        };
        writeSettings(&path, &settings).unwrap();
        assert_eq!(
            readSettings(&path).unwrap().stageLimits,
            settings.stageLimits
        );
        for outside in [
            r#"{"stageLimits":{"maxObjects":3}}"#,
            r#"{"stageLimits":{"emptyPercent":101}}"#,
        ] {
            std::fs::write(&path, outside).unwrap();
            let fault = readSettings(&path).err().unwrap();
            assert_eq!(fault.code, "file.settingsInvalid");
            assert!(fault.details.contains("stageLimits"));
        }
    }
    #[test]
    fn theObservingLocationIsKeptWhenSavedAndAPlaceOffTheEarthIsAFault() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("armillary").join("client.json");
        // Settings that name no location hold none, and are written without one.
        writeSettings(&path, &Settings::default()).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("location"));
        assert_eq!(readSettings(&path).unwrap().location, None);
        let sydney = crate::sky::Location {
            latitude: -33.9,
            longitude: 151.2,
        };
        let settings = Settings {
            language: Some("la".into()),
            location: Some(sydney),
            ..Settings::default()
        };
        writeSettings(&path, &settings).unwrap();
        let read = readSettings(&path).unwrap();
        assert_eq!(read.location, Some(sydney));
        assert_eq!(read.language.as_deref(), Some("la"));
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
