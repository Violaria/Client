//! A companion belongs to the local CLI user and survives project changes.
use crate::Durable;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, io, path::Path};

#[derive(Serialize, Deserialize)]
struct Buddy {
    Name: String,
    Species: String,
    Icon: String,
    Pets: u64,
    Muted: bool,
}
const Creatures: &[(&str, &str)] = &[
    ("Owl", "🦉"),
    ("Cat", "🐈"),
    ("Turtle", "🐢"),
    ("Rabbit", "🐇"),
    ("Snail", "🐌"),
    ("Penguin", "🐧"),
];
fn Invalid(Reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, Reason)
}

fn Read(Home: &Path) -> io::Result<Option<Buddy>> {
    match fs::read(Home.join("buddy.json")) {
        Ok(Bytes) => Ok(Some(serde_json::from_slice(&Bytes)?)),
        Err(E) if E.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(E) => Err(E),
    }
}

pub(super) fn Greeting(Home: &Path) -> io::Result<Option<String>> {
    Ok(Read(Home)?
        .filter(|B| !B.Muted)
        .map(|B| format!("{} {}", B.Icon, B.Name)))
}
pub(super) fn Command(Home: &Path, Args: &[&str]) -> io::Result<Value> {
    fs::create_dir_all(Home)?;
    let Lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(Home.join("buddy.lock"))?;
    Lock.lock()?;
    let mut Buddy = Read(Home)?;
    match Args {
        [] | ["Card"] => {
            return Ok(json!({"Buddy":Buddy,"Commands":["Hatch [Name]","Pet","Mute","Unmute"]}));
        }
        ["Hatch", Words @ ..] if Buddy.is_none() => {
            let Index = uuid::Uuid::new_v4().as_u128() % Creatures.len() as u128;
            let (Species, Icon) = Creatures[Index as usize];
            let Name = if Words.is_empty() {
                Species.into()
            } else {
                Words.join(" ")
            };
            if Name.len() > 64 || Name.chars().any(char::is_control) {
                return Err(Invalid("Invalid companion name"));
            }
            Buddy = Some(Buddy {
                Name,
                Species: Species.into(),
                Icon: Icon.into(),
                Pets: 0,
                Muted: false,
            });
        }
        ["Hatch", ..] => return Err(Invalid("A companion has already hatched")),
        ["Pet"] | ["Mute"] | ["Unmute"] => {
            let B = Buddy
                .as_mut()
                .ok_or_else(|| Invalid("Hatch a companion with /buddy hatch"))?;
            if Args == ["Pet"] {
                B.Pets = B.Pets.saturating_add(1);
            } else {
                B.Muted = Args == ["Mute"];
            }
        }
        _ => {
            return Err(Invalid(
                "Usage: /buddy [card | hatch [name] | pet | mute | unmute]",
            ));
        }
    }
    Durable::ReplaceFile(&Home.join("buddy.json"), &serde_json::to_vec(&Buddy)?)?;
    Ok(json!({"Buddy":Buddy}))
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn PetAndMuteSurviveReopen() {
        let Dir = tempfile::tempdir().unwrap();
        let Path = Dir.path();
        Command(Path, &["Hatch", "Pip"]).unwrap();
        assert!(Command(Path, &["Hatch", "Second"]).is_err());
        assert_eq!(Command(Path, &["Pet"]).unwrap()["Buddy"]["Pets"], 1);
        Command(Path, &["Mute"]).unwrap();
        assert!(Greeting(Path).unwrap().is_none());
        Command(Path, &["Unmute"]).unwrap();
        assert!(Greeting(Path).unwrap().unwrap().contains("Pip"));
    }
}
