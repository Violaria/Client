//! The text of a Session, as `/copy` and `/export` take it.
use crate::{
    Locale,
    messages::Message as M,
    transport::{Failure, Result},
    wire::optionalText,
};
use serde_json::Value;
use std::{io::Write, path::Path};

/// The joined text blocks of a message; tool work and reasoning are left out.
fn words(message: &Value) -> String {
    let blocks = message["blocks"].as_array().into_iter().flatten();
    let texts: Vec<_> = blocks
        .filter(|block| block["kind"] == "text")
        .map(|block| optionalText(block, "text"))
        .filter(|text| !text.is_empty())
        .collect();
    texts.join("\n\n")
}
/// The reply `number` back from the newest one, which is 1.
pub fn reply(snapshot: &Value, number: usize) -> Option<String> {
    snapshot["messages"]
        .as_array()?
        .iter()
        .rev()
        .filter(|message| message["role"] == "assistant")
        .map(words)
        .filter(|text| !text.is_empty())
        .nth(number.checked_sub(1)?)
}
/// What was said in a Session, as Markdown.
pub fn markdown(snapshot: &Value, locale: &Locale) -> String {
    let mut document = String::new();
    for message in snapshot["messages"].as_array().into_iter().flatten() {
        let speaker = match message["role"].as_str() {
            Some("user") => match crate::inputs::sourceLabel(&message["source"]) {
                Some(label) => locale.t(label),
                None => locale.t(M::RoleUser),
            },
            Some("assistant") => optionalText(&snapshot["session"]["recipe"], "id").to_owned(),
            _ => continue,
        };
        let text = words(message);
        if !text.is_empty() {
            document.push_str(&format!("## {speaker}\n\n{text}\n\n"));
        }
    }
    document
}
/// Writes a new file only its owner can read.
pub fn save(path: &Path, text: &str) -> Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(path)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .map_err(|error| Failure::new("file.export", format!("{}: {error}", path.display())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn session() -> Value {
        json!({"session":{"recipe":{"id":"coder"}},"messages":[
            {"role":"user","blocks":[{"kind":"text","text":"Question"}]},
            {"role":"assistant","blocks":[{"kind":"reasoning","text":"Hidden"},{"kind":"text","text":"First"}]},
            {"role":"tool","blocks":[{"kind":"toolResult","toolResult":{}}]},
            {"role":"assistant","blocks":[{"kind":"toolCall","toolCall":{}}]},
            {"role":"assistant","blocks":[{"kind":"text","text":"Second"}]}]})
    }
    #[test]
    fn repliesCountBackFromTheNewestWithText() {
        let session = session();
        assert_eq!(reply(&session, 1).as_deref(), Some("Second"));
        assert_eq!(reply(&session, 2).as_deref(), Some("First"));
        assert_eq!(reply(&session, 3), None);
        assert_eq!(reply(&session, 0), None);
    }
    #[test]
    fn exportHoldsWhatWasSaidAndNeverReplacesAFile() {
        let text = markdown(&session(), &Locale::new("en"));
        assert!(text.contains("Question") && text.contains("## coder\n\nSecond"));
        assert!(!text.contains("Hidden"));
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("session.md");
        save(&path, &text).unwrap();
        assert_eq!(save(&path, "other").unwrap_err().code, "file.export");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }
}
