//! Settings and data types shared by client views.
use crate::Transport::{Failure, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
/// A place on Earth in degrees, north and east positive.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Location {
    pub Latitude: f64,
    pub Longitude: f64,
}
impl Location {
    /// Whether both angles are within their limits.
    pub fn OnEarth(&self) -> bool {
        self.Latitude.abs() <= LatitudeLimit && self.Longitude.abs() <= LongitudeLimit
    }
}
pub const LatitudeLimit: f64 = 90.0;
pub const LongitudeLimit: f64 = 180.0;

pub const MaxSceneObjects: u64 = 2;
pub const MaxPercent: u64 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StageLimits {
    pub MaxObjects: u64,
    pub EmptyPercent: u64,
}

impl Default for StageLimits {
    fn default() -> Self {
        Self {
            MaxObjects: MaxSceneObjects,
            EmptyPercent: 33,
        }
    }
}

impl StageLimits {
    pub fn Valid(self) -> bool {
        self.MaxObjects <= MaxSceneObjects && self.EmptyPercent <= MaxPercent
    }

    pub fn IsDefault(&self) -> bool {
        *self == Self::default()
    }
}

pub const StageElementNames: [&str; 11] = [
    "Tree",
    "Owl",
    "Cloud",
    "Island",
    "Ufo",
    "Rainbow",
    "ChristmasTree",
    "PumpkinLantern",
    "Lighthouse",
    "Whale",
    "HotAirBalloon",
];
/// Names of elements that left the cast; settings may still hold them.
pub const RetiredStageElements: [&str; 21] = [
    "Pianist",
    "Painter",
    "Astronaut",
    "Rabbit",
    "Stargazer",
    "Wizard",
    "Dragon",
    "Santa",
    "BlackCat",
    "Bats",
    "Ghost",
    "Skeleton",
    "Vampire",
    "Witch",
    "Windmill",
    "MeteorShower",
    "Cat",
    "Dog",
    "Fireworks",
    "EasterRabbit",
    "Clown",
];
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpIdentitySettings {
    pub Issuer: String,
    pub ClientId: String,
    /// The private file that receives the ID token.
    pub File: PathBuf,
    /// The private file that holds the client's password.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub PasswordFile: Option<String>,
    /// The port the browser returns to; any free one when the provider takes any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub Port: Option<u16>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Settings {
    #[serde(alias = "language")]
    #[serde(rename = "Language")]
    pub Language: Option<String>,
    #[serde(alias = "sessionId")]
    #[serde(rename = "SessionId")]
    pub SessionId: Option<String>,
    #[serde(default, alias = "selectedSessions")]
    #[serde(rename = "SelectedSessions")]
    pub SelectedSessions: BTreeMap<String, String>,
    /// Where the sky clock is observed from; a client that saved none uses its default.
    #[serde(skip_serializing_if = "Option::is_none", alias = "location")]
    #[serde(rename = "Location")]
    pub Location: Option<Location>,
    /// The names of the elements kept off the stage in front of the sky clock.
    #[serde(default, skip_serializing_if = "Vec::is_empty", alias = "stageWithout")]
    #[serde(rename = "StageWithout")]
    pub StageWithout: Vec<String>,
    #[serde(
        default,
        skip_serializing_if = "StageLimits::IsDefault",
        alias = "stageLimits"
    )]
    #[serde(rename = "StageLimits")]
    pub StageLimits: StageLimits,
    /// The approval mode new Sessions start in: `Ask`, `auto` or `approveAll`.
    #[serde(skip_serializing_if = "Option::is_none", alias = "approvalMode")]
    #[serde(rename = "ApprovalMode")]
    pub ApprovalMode: Option<ArmillaryProtocol::ApprovalMode>,
    /// The server the stored key belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none", alias = "server")]
    #[serde(rename = "Server")]
    pub Server: Option<String>,
    /// Whether a client that stays open updates itself; a client that saved none does.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        alias = "automaticUpdate"
    )]
    #[serde(rename = "AutomaticUpdate")]
    pub AutomaticUpdate: Option<bool>,
    /// Whether this device stays connected once the interface is closed; a client that saved none does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub BackgroundConnection: Option<bool>,
    /// The enterprise identity for signing in to MCP servers.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        alias = "mcpIdentity"
    )]
    #[serde(rename = "McpIdentity")]
    pub McpIdentity: Option<McpIdentitySettings>,
}

pub fn LoadSettings() -> Result<Settings> {
    ReadSettings(&crate::Profile::SettingsPath()?)
}
pub fn ReadSettings(Path: &Path) -> Result<Settings> {
    let Invalid = |Error: &dyn std::fmt::Display| {
        Failure::New(
            "File.SettingsInvalid",
            format!("{}: {Error}", Path.display()),
        )
    };
    match std::fs::read(Path) {
        Ok(Bytes) => {
            let mut Settings: Settings =
                serde_json::from_slice(&Bytes).map_err(|Error| Invalid(&Error))?;
            if Settings
                .Location
                .is_some_and(|Location| !Location.OnEarth())
            {
                return Err(Invalid(
                    &"location is not a latitude and longitude in degrees",
                ));
            }
            Settings
                .StageWithout
                .retain(|Name| !RetiredStageElements.contains(&Name.as_str()));
            if let Some(Unknown) = Settings
                .StageWithout
                .iter()
                .find(|Name| !StageElementNames.contains(&Name.as_str()))
            {
                return Err(Invalid(&format!(
                    "StageWithout names no element of the stage: {Unknown}"
                )));
            }
            if !Settings.StageLimits.Valid() {
                return Err(Invalid(
                    &"StageLimits is outside the ranges for maxObjects or emptyPercent",
                ));
            }
            Ok(Settings)
        }
        Err(Error) if Error.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(Error) => Err(Invalid(&Error)),
    }
}
/// Apply one client's change to the current profile under a cross-process lock.
pub fn UpdateSettings(Current: &mut Settings, Change: impl FnOnce(&mut Settings)) -> Result<()> {
    *Current = UpdateSettingsAt(&crate::Profile::SettingsPath()?, Change)?;
    Ok(())
}
pub fn UpdateSettingsAt(PathName: &Path, Change: impl FnOnce(&mut Settings)) -> Result<Settings> {
    let Fail = |Error: std::io::Error| Failure::New("File.Settings", Error.to_string());
    if let Some(Parent) = PathName.parent() {
        std::fs::create_dir_all(Parent).map_err(Fail)?;
    }
    let Lock = std::fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(PathName.with_added_extension("Lock"))
        .map_err(Fail)?;
    Lock.lock().map_err(Fail)?;
    let mut Current = ReadSettings(PathName)?;
    Change(&mut Current);
    WriteSettings(PathName, &Current)?;
    Ok(Current)
}
pub fn WriteSettings(Path: &Path, Settings: &Settings) -> Result<()> {
    if let Some(Parent) = Path.parent() {
        std::fs::create_dir_all(Parent).map_err(|_| {
            Failure::New(
                "File.Settings",
                "Could not create client settings directory",
            )
        })?;
    }
    crate::Durable::ReplaceFile(
        Path,
        &serde_json::to_vec_pretty(Settings)
            .map_err(|Error| Failure::New("File.Settings", Error.to_string()))?,
    )
    .map_err(|_| Failure::New("File.Settings", "Could not save client settings"))
}
