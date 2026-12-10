//! Settings and data types shared by client views.
use crate::Transport::{Failure, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
/// A place on Earth in degrees, north and east positive.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Location {
    pub latitude: f64,
    pub longitude: f64,
}
impl Location {
    /// Whether both angles are within their limits.
    pub fn onEarth(&self) -> bool {
        self.latitude.abs() <= LATITUDE_LIMIT && self.longitude.abs() <= LONGITUDE_LIMIT
    }
}
pub const LATITUDE_LIMIT: f64 = 90.0;
pub const LONGITUDE_LIMIT: f64 = 180.0;

pub const MAX_SCENE_OBJECTS: u64 = 2;
pub const MAX_PERCENT: u64 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct StageLimits {
    pub maxObjects: u64,
    pub emptyPercent: u64,
}

impl Default for StageLimits {
    fn default() -> Self {
        Self {
            maxObjects: MAX_SCENE_OBJECTS,
            emptyPercent: 33,
        }
    }
}

impl StageLimits {
    pub fn valid(self) -> bool {
        self.maxObjects <= MAX_SCENE_OBJECTS && self.emptyPercent <= MAX_PERCENT
    }

    pub fn isDefault(&self) -> bool {
        *self == Self::default()
    }
}

pub const StageElementNames: [&'static str; 29] = [
    "tree",
    "owl",
    "rabbit",
    "stargazer",
    "wizard",
    "cloud",
    "island",
    "ufo",
    "dragon",
    "rainbow",
    "christmasTree",
    "santa",
    "pumpkinLantern",
    "blackCat",
    "bats",
    "ghost",
    "skeleton",
    "vampire",
    "witch",
    "lighthouse",
    "windmill",
    "whale",
    "hotAirBalloon",
    "meteorShower",
    "cat",
    "dog",
    "fireworks",
    "easterRabbit",
    "clown",
];
pub const RetiredStageElements: [&'static str; 3] = ["pianist", "painter", "astronaut"];
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct McpIdentitySettings {
    pub issuer: String,
    pub clientId: String,
    /// The private file that receives the ID token.
    pub file: PathBuf,
    /// The private file that holds the client's password.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passwordFile: Option<String>,
    /// The port the browser returns to; any free one when the provider takes any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Settings {
    #[serde(alias = "language")]
    pub Language: Option<String>,
    #[serde(alias = "sessionId")]
    pub SessionId: Option<String>,
    #[serde(default, alias = "selectedSessions")]
    pub SelectedSessions: BTreeMap<String, String>,
    /// Where the sky clock is observed from; a client that saved none uses its default.
    #[serde(skip_serializing_if = "Option::is_none", alias = "location")]
    pub Location: Option<Location>,
    /// The names of the elements kept off the stage in front of the sky clock.
    #[serde(default, skip_serializing_if = "Vec::is_empty", alias = "stageWithout")]
    pub StageWithout: Vec<String>,
    #[serde(
        default,
        skip_serializing_if = "StageLimits::isDefault",
        alias = "stageLimits"
    )]
    pub StageLimits: StageLimits,
    /// The approval mode new Sessions start in: `ask`, `auto` or `approveAll`.
    #[serde(skip_serializing_if = "Option::is_none", alias = "approvalMode")]
    pub ApprovalMode: Option<ArmillaryProtocol::ApprovalMode>,
    /// The server the stored key belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none", alias = "server")]
    pub Server: Option<String>,
    /// Whether a client that stays open updates itself; a client that saved none does.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        alias = "automaticUpdate"
    )]
    pub AutomaticUpdate: Option<bool>,
    /// The enterprise identity for signing in to MCP servers.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        alias = "mcpIdentity"
    )]
    pub McpIdentity: Option<McpIdentitySettings>,
}

pub fn LoadSettings() -> Result<Settings> {
    ReadSettings(&crate::Profile::SettingsPath()?)
}
pub fn ReadSettings(path: &Path) -> Result<Settings> {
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
                .Location
                .is_some_and(|location| !location.onEarth())
            {
                return Err(invalid(
                    &"location is not a latitude and longitude in degrees",
                ));
            }
            settings
                .StageWithout
                .retain(|name| !RetiredStageElements.contains(&name.as_str()));
            if let Some(unknown) = settings
                .StageWithout
                .iter()
                .find(|name| !StageElementNames.contains(&name.as_str()))
            {
                return Err(invalid(&format!(
                    "StageWithout names no element of the stage: {unknown}"
                )));
            }
            if !settings.StageLimits.valid() {
                return Err(invalid(
                    &"StageLimits is outside the ranges for maxObjects or emptyPercent",
                ));
            }
            Ok(settings)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(error) => Err(invalid(&error)),
    }
}
/// Apply one client's change to the current profile under a cross-process lock.
pub fn UpdateSettings(Current: &mut Settings, Change: impl FnOnce(&mut Settings)) -> Result<()> {
    *Current = UpdateSettingsAt(&crate::Profile::SettingsPath()?, Change)?;
    Ok(())
}
pub fn UpdateSettingsAt(PathName: &Path, Change: impl FnOnce(&mut Settings)) -> Result<Settings> {
    let Fail = |Error: std::io::Error| Failure::new("file.settings", Error.to_string());
    if let Some(Parent) = PathName.parent() {
        std::fs::create_dir_all(Parent).map_err(Fail)?;
    }
    let Lock = std::fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(PathName.with_added_extension("lock"))
        .map_err(Fail)?;
    Lock.lock().map_err(Fail)?;
    let mut Current = ReadSettings(PathName)?;
    Change(&mut Current);
    WriteSettings(PathName, &Current)?;
    Ok(Current)
}
pub fn WriteSettings(path: &Path, settings: &Settings) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| {
            Failure::new(
                "file.settings",
                "Could not create client settings directory",
            )
        })?;
    }
    crate::Durable::ReplaceFile(
        path,
        &serde_json::to_vec_pretty(settings)
            .map_err(|error| Failure::new("file.settings", error.to_string()))?,
    )
    .map_err(|_| Failure::new("file.settings", "Could not save client settings"))
}
