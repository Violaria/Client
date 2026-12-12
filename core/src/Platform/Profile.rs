//! Credentials and shared locations in the operating system user profile.
use crate::Transport::{Failure, Result};
use std::path::{Path, PathBuf};
pub fn SettingsPath() -> Result<PathBuf> {
    Ok(BaseDirectory("XDG_CONFIG_HOME", ".config")?
        .join("armillary")
        .join("client.json"))
}
/// The directory of this client's configuration, with the operator's skills and plugins.
pub fn ConfigHome() -> Result<PathBuf> {
    Ok(BaseDirectory("XDG_CONFIG_HOME", ".config")?.join("armillary"))
}
/// The file this client keeps its key in.
pub fn KeyPath() -> Result<PathBuf> {
    Ok(BaseDirectory("XDG_CONFIG_HOME", ".config")?
        .join("armillary")
        .join("key"))
}
/// Replaces the key file with `key`, readable by its owner only.
pub fn StoreKey(PathName: &Path, Key: &str) -> Result<()> {
    crate::Durable::ReplaceFile(PathName, format!("{Key}\n").as_bytes())
        .map_err(|Error| Failure::New("File.Key", Error.to_string()))
}
/// Removes the key file; an absent file is already removed.
pub fn RemoveKey(Path: &Path) -> Result<()> {
    match std::fs::remove_file(Path) {
        Err(Error) if Error.kind() != std::io::ErrorKind::NotFound => {
            Err(Failure::New("File.Key", Error.to_string()))
        }
        _ => Ok(()),
    }
}
/// The directory of this client's durable state.
pub fn StateHome() -> Result<PathBuf> {
    Ok(BaseDirectory("XDG_STATE_HOME", ".local/state")?.join("armillary"))
}
/// An XDG base directory: the variable when set, else its standard place
/// under the home directory. Without either there is no place to name.
fn BaseDirectory(Variable: &str, UnderHome: &str) -> Result<PathBuf> {
    #[cfg(windows)]
    let Named = std::env::var_os(Variable).or_else(|| {
        let Name = if Variable == "XDG_CONFIG_HOME" {
            "APPDATA"
        } else {
            "LOCALAPPDATA"
        };
        std::env::var_os(Name)
    });
    #[cfg(not(windows))]
    let Named = std::env::var_os(Variable);
    BaseDirectoryFrom(Named, std::env::var_os("HOME"), Variable, UnderHome)
}
fn BaseDirectoryFrom(
    Named: Option<std::ffi::OsString>,
    Home: Option<std::ffi::OsString>,
    Variable: &str,
    UnderHome: &str,
) -> Result<PathBuf> {
    if let Some(Named) = Named {
        return Ok(PathBuf::from(Named));
    }
    let Home = Home
        .ok_or_else(|| Failure::New("File.Home", format!("Neither {Variable} nor HOME is set")))?;
    Ok(PathBuf::from(Home).join(UnderHome))
}
/// Absent settings are the initial state; unreadable or invalid settings are a
/// fault, because saving over them would discard the user's selections.
#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn MissingProfileDirectoryIsReported() {
        let Named = BaseDirectoryFrom(Some("/xdg".into()), None, "XDG_STATE_HOME", ".local/state");
        assert_eq!(Named.unwrap(), PathBuf::from("/xdg"));
        let UnderHome = BaseDirectoryFrom(
            None,
            Some("/home/u".into()),
            "XDG_STATE_HOME",
            ".local/state",
        );
        assert_eq!(UnderHome.unwrap(), PathBuf::from("/home/u/.local/state"));
        let Fault = BaseDirectoryFrom(None, None, "XDG_STATE_HOME", ".local/state").unwrap_err();
        assert_eq!(Fault.Code, "File.Home");
        assert!(Fault.Details.contains("XDG_STATE_HOME"));
    }
}
