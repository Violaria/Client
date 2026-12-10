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
        .map_err(|Error| Failure::new("file.key", Error.to_string()))
}
/// Removes the key file; an absent file is already removed.
pub fn RemoveKey(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(Failure::new("file.key", error.to_string()))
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
fn BaseDirectory(variable: &str, underHome: &str) -> Result<PathBuf> {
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
    BaseDirectoryFrom(named, std::env::var_os("HOME"), variable, underHome)
}
fn BaseDirectoryFrom(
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
#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn MissingProfileDirectoryIsReported() {
        let named = BaseDirectoryFrom(Some("/xdg".into()), None, "XDG_STATE_HOME", ".local/state");
        assert_eq!(named.unwrap(), PathBuf::from("/xdg"));
        let underHome = BaseDirectoryFrom(
            None,
            Some("/home/u".into()),
            "XDG_STATE_HOME",
            ".local/state",
        );
        assert_eq!(underHome.unwrap(), PathBuf::from("/home/u/.local/state"));
        let fault = BaseDirectoryFrom(None, None, "XDG_STATE_HOME", ".local/state").unwrap_err();
        assert_eq!(fault.code, "file.home");
        assert!(fault.details.contains("XDG_STATE_HOME"));
    }
}
