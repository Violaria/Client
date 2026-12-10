//! A companion belongs to the local CLI user and survives project changes.
use crate::Durable;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, io, path::Path};

#[derive(Serialize, Deserialize)]
struct Buddy {
    name: String,
    species: String,
    icon: String,
    pets: u64,
    muted: bool,
}
const CREATURES: &[(&str, &str)] = &[
    ("owl", "🦉"),
    ("cat", "🐈"),
    ("turtle", "🐢"),
    ("rabbit", "🐇"),
    ("snail", "🐌"),
    ("penguin", "🐧"),
];
fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, reason)
}

fn read(home: &Path) -> io::Result<Option<Buddy>> {
    match fs::read(home.join("buddy.json")) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub(super) fn greeting(home: &Path) -> io::Result<Option<String>> {
    Ok(read(home)?
        .filter(|b| !b.muted)
        .map(|b| format!("{} {}", b.icon, b.name)))
}
pub(super) fn command(home: &Path, args: &[&str]) -> io::Result<Value> {
    fs::create_dir_all(home)?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(home.join("buddy.lock"))?;
    lock.lock()?;
    let mut buddy = read(home)?;
    match args {
        [] | ["card"] => {
            return Ok(json!({"buddy":buddy,"commands":["hatch [name]","pet","mute","unmute"]}));
        }
        ["hatch", words @ ..] if buddy.is_none() => {
            let index = uuid::Uuid::new_v4().as_u128() % CREATURES.len() as u128;
            let (species, icon) = CREATURES[index as usize];
            let name = if words.is_empty() {
                species.into()
            } else {
                words.join(" ")
            };
            if name.len() > 64 || name.chars().any(char::is_control) {
                return Err(invalid("Invalid companion name"));
            }
            buddy = Some(Buddy {
                name,
                species: species.into(),
                icon: icon.into(),
                pets: 0,
                muted: false,
            });
        }
        ["hatch", ..] => return Err(invalid("A companion has already hatched")),
        ["pet"] | ["mute"] | ["unmute"] => {
            let b = buddy
                .as_mut()
                .ok_or_else(|| invalid("Hatch a companion with /buddy hatch"))?;
            if args == ["pet"] {
                b.pets = b.pets.saturating_add(1);
            } else {
                b.muted = args == ["mute"];
            }
        }
        _ => {
            return Err(invalid(
                "Usage: /buddy [card | hatch [name] | pet | mute | unmute]",
            ));
        }
    }
    Durable::ReplaceFile(&home.join("buddy.json"), &serde_json::to_vec(&buddy)?)?;
    Ok(json!({"buddy":buddy}))
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn petAndMuteSurviveReopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        command(path, &["hatch", "Pip"]).unwrap();
        assert!(command(path, &["hatch", "Second"]).is_err());
        assert_eq!(command(path, &["pet"]).unwrap()["buddy"]["pets"], 1);
        command(path, &["mute"]).unwrap();
        assert!(greeting(path).unwrap().is_none());
        command(path, &["unmute"]).unwrap();
        assert!(greeting(path).unwrap().unwrap().contains("Pip"));
    }
}
