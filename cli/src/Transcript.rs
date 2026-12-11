//! The text of a Session, as `/copy` and `/export` take it.
use crate::{
    Locale,
    Messages::Message as M,
    Transport::{Failure, Result},
    Wire::OptionalText,
};
use serde_json::Value;
use std::{io::Write, path::Path};

/// The joined text blocks of a message; tool work and reasoning are left out.
fn Words(Message: &Value) -> String {
    let Blocks = Message["Blocks"].as_array().into_iter().flatten();
    let Texts: Vec<_> = Blocks
        .filter(|Block| Block["Kind"] == "Text")
        .map(|Block| OptionalText(Block, "Text"))
        .filter(|Text| !Text.is_empty())
        .collect();
    Texts.join("\n\n")
}
/// The reply `number` back from the newest one, which is 1.
pub fn Reply(Snapshot: &Value, Number: usize) -> Option<String> {
    Snapshot["Messages"]
        .as_array()?
        .iter()
        .rev()
        .filter(|Message| Message["Role"] == "Assistant")
        .map(Words)
        .filter(|Text| !Text.is_empty())
        .nth(Number.checked_sub(1)?)
}
/// What was said in a Session, as Markdown.
pub fn Markdown(Snapshot: &Value, Locale: &Locale) -> String {
    let mut Document = String::new();
    for Message in Snapshot["Messages"].as_array().into_iter().flatten() {
        let Speaker = match Message["Role"].as_str() {
            Some("User") => match crate::Inputs::SourceLabel(&Message["Source"]) {
                Some(Label) => Locale.T(Label),
                None => Locale.T(M::RoleUser),
            },
            Some("Assistant") => OptionalText(&Snapshot["Session"]["Recipe"], "Id").to_owned(),
            _ => continue,
        };
        let Text = Words(Message);
        if !Text.is_empty() {
            Document.push_str(&format!("## {Speaker}\n\n{Text}\n\n"));
        }
    }
    Document
}
/// Writes a new file only its owner can read.
pub fn Save(Path: &Path, Text: &str) -> Result<()> {
    let mut Options = std::fs::OpenOptions::new();
    Options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        Options.mode(0o600);
    }
    Options
        .open(Path)
        .and_then(|mut File| File.write_all(Text.as_bytes()))
        .map_err(|Error| Failure::New("File.Export", format!("{}: {Error}", Path.display())))
}

#[cfg(test)]
mod Tests {
    use super::*;
    use serde_json::json;
    fn Session() -> Value {
        json!({"Session":{"Recipe":{"Id":"coder"}},"Messages":[
            {"Role":"User","Blocks":[{"Kind":"Text","Text":"Question"}]},
            {"Role":"Assistant","Blocks":[{"Kind":"Reasoning","Text":"Hidden"},{"Kind":"Text","Text":"First"}]},
            {"Role":"Tool","Blocks":[{"Kind":"ToolResult","ToolResult":{}}]},
            {"Role":"Assistant","Blocks":[{"Kind":"ToolCall","ToolCall":{}}]},
            {"Role":"Assistant","Blocks":[{"Kind":"Text","Text":"Second"}]}]})
    }
    #[test]
    fn RepliesCountBackFromTheNewestWithText() {
        let Session = Session();
        assert_eq!(Reply(&Session, 1).as_deref(), Some("Second"));
        assert_eq!(Reply(&Session, 2).as_deref(), Some("First"));
        assert_eq!(Reply(&Session, 3), None);
        assert_eq!(Reply(&Session, 0), None);
    }
    #[test]
    fn ExportHoldsWhatWasSaidAndNeverReplacesAFile() {
        let Text = Markdown(&Session(), &Locale::New("en"));
        assert!(Text.contains("Question") && Text.contains("## coder\n\nSecond"));
        assert!(!Text.contains("Hidden"));
        let Directory = tempfile::tempdir().unwrap();
        let Path = Directory.path().join("session.md");
        Save(&Path, &Text).unwrap();
        assert_eq!(Save(&Path, "Other").unwrap_err().Code, "File.Export");
        assert_eq!(std::fs::read_to_string(&Path).unwrap(), Text);
    }
}
