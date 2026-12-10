//! The commands of the terminal interface that work on the folder it was
//! started in, on this computer.
use super::{
    ProjectBuddy,
    ProjectEditor::{self, Editor},
    ProjectPlugins,
};
use crate::{
    Locale,
    App::State::{configHome, stateHome},
    Messages::Message as M,
    Present::{self, Role, Text, dim, plain, span},
    Transport::{Failure, Result},
};
use ArmillaryProject::{Project, FolderWorkspace::Folder};
use serde_json::{Value, json};
use std::path::Path;

/// The commands, as the interface suggests them.
pub(crate) const COMMANDS: [(&str, M<'static>); 12] = [
    ("/diff", M::DeskDifference),
    ("/rewind", M::DeskRewind),
    ("/files", M::DeskFiles),
    ("/commit", M::DeskCommit),
    ("/commit-push-pr", M::DeskPullRequest),
    ("/pr_comments", M::DeskComments),
    ("/init", M::DeskInstructions),
    ("/init-verifiers", M::DeskVerifiers),
    ("/plugin", M::DeskPlugins),
    ("/ide", M::DeskEditors),
    ("/torch", M::DeskTorch),
    ("/buddy", M::DeskBuddy),
];

/// The operator's companion, as it greets them.
pub(crate) fn greeting() -> Option<String> {
    let home = stateHome().ok()?;
    // A companion that cannot be read stays away.
    ProjectBuddy::greeting(&home).ok().flatten()
}
/// One turn of the Session shown: what the person wrote and what it changed.
pub(crate) struct Turn {
    pub text: String,
    /// The calls that changed files, with the paths.
    pub changes: Vec<(String, String)>,
    /// The files that were read or changed.
    pub files: Vec<String>,
}
/// The turns of a Session, oldest first.
pub(crate) fn turns(snapshot: Option<&Value>) -> Vec<Turn> {
    let mut turns: Vec<Turn> = Vec::new();
    let messages = snapshot.and_then(|snapshot| snapshot["messages"].as_array());
    for message in messages.into_iter().flatten() {
        let blocks = message["blocks"].as_array().into_iter().flatten();
        if message["role"] == "user" {
            turns.push(Turn {
                text: blocks
                    .filter_map(|block| block["text"].as_str())
                    .flat_map(str::lines)
                    .next()
                    .unwrap_or_default()
                    .to_owned(),
                changes: Vec::new(),
                files: Vec::new(),
            });
            continue;
        }
        let Some(turn) = turns.last_mut() else {
            continue;
        };
        for call in blocks.map(|block| &block["toolCall"]) {
            let (Some(id), Some(name), Some(path)) = (
                call["id"].as_str(),
                call["name"].as_str(),
                call["arguments"]["path"].as_str(),
            ) else {
                continue;
            };
            let changes = matches!(name, "Write" | "Edit" | "NotebookEdit");
            if changes {
                turn.changes.push((id.into(), path.into()));
            }
            if changes || matches!(name, "Read" | "InspectFile") {
                turn.files.push(path.into());
            }
        }
    }
    turns
}
/// Takes back the file changes of the last turns, or lists the turns that changed files.
fn rewind(path: &str, words: &[&str], turns: &[Turn]) -> Result<Value> {
    let failed = |error: std::io::Error| Failure::new("folder.rewind", error.to_string());
    let count = match words {
        [] => {
            return Ok(json!({"turns":turns
                .iter()
                .rev()
                .enumerate()
                .filter(|(_, turn)| !turn.changes.is_empty())
                .map(|(index, turn)| {
                    let mut paths: Vec<_> = turn.changes.iter().map(|(_, path)| path).collect();
                    paths.sort();
                    paths.dedup();
                    json!({"count":index + 1,"text":turn.text,"paths":paths})
                })
                .collect::<Vec<_>>()}));
        }
        [count] => count.parse::<usize>().ok().filter(|count| *count > 0),
        _ => None,
    }
    .ok_or_else(|| Failure::new("argument.invalid", "Usage: /rewind [TURNS]"))?;
    let calls: Vec<_> = turns[turns.len().saturating_sub(count)..]
        .iter()
        .flat_map(|turn| turn.changes.iter().map(|(call, _)| call.clone()))
        .collect();
    let state = stateHome()?;
    let restored = Folder::open(Path::new(path))
        .and_then(|folder| folder.rewind(&state, &calls))
        .map_err(failed)?;
    Ok(json!({ "restored": restored }))
}

/// What a command came to: `{"message"}` for the model, `{"shown"}` for the
/// person, or nothing when the folder has no such command.
pub(crate) async fn run(
    server: &str,
    path: &str,
    line: &str,
    turns: &[Turn],
) -> Result<Option<Value>> {
    let failed = |error: std::io::Error| Failure::new("folder.command", error.to_string());
    let (name, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let rest = rest.trim();
    let words: Vec<_> = rest.split_whitespace().collect();
    let mut project = Project::open(Path::new(path)).map_err(failed)?;
    project.loadSkills(&configHome()?);
    if let Some(texts) = project.prompt(name, rest).await.map_err(failed)? {
        return Ok(Some(json!({"message":texts.join("\n\n")})));
    }
    let shown = match name {
        "/diff" => {
            let mut args = vec!["diff", "--no-color", "--no-ext-diff"];
            if words.is_empty() {
                args.push("HEAD");
            }
            args.extend(&words);
            json!({"difference":project.git(&args).await.map_err(failed)?})
        }
        "/rewind" => rewind(path, &words, turns)?,
        "/files" => {
            let mut files: Vec<_> = turns.iter().flat_map(|turn| &turn.files).collect();
            files.sort();
            files.dedup();
            json!({ "files": files })
        }
        "/torch" => json!({"record":project.torch().await.map_err(failed)?}),
        "/buddy" => json!({"record":ProjectBuddy::command(&stateHome()?, &words).map_err(failed)?}),
        "/plugin" => json!({"plugins":ProjectPlugins::command(&words).await?}),
        "/ide" if words.first() == Some(&"install") => {
            let program = words.get(1).copied().unwrap_or("code");
            ProjectEditor::install(server, program).await?;
            json!({"installed":program})
        }
        "/ide" if words.first() == Some(&"open") && words.len() > 1 => {
            let place = rest["open".len()..].trim();
            let (file, at) = match place.rsplit_once(':') {
                Some((file, line)) if line.parse::<u64>().is_ok() => (file, line.parse().ok()),
                _ => (place, None),
            };
            let editors = Editor::around(&project.root).await?;
            let editor = editors.first().ok_or_else(|| {
                Failure::new("project.failed", "No editor holds this folder open")
            })?;
            editor.open(&project.root.join(file), at).await?;
            json!({"opened":editor.editor})
        }
        "/ide" => {
            let editors = Editor::around(&project.root).await?;
            json!({"editors":editors.iter().map(|editor| &editor.editor).collect::<Vec<_>>()})
        }
        _ => return Ok(None),
    };
    Ok(Some(json!({ "shown": shown })))
}

/// What a command shows, laid out.
pub(crate) fn page(locale: &Locale, shown: &Value) -> Text {
    let mut text = Text::default();
    if let Some(difference) = shown["difference"].as_str() {
        if difference.is_empty() {
            text.row(vec![dim(locale.t(M::ProjectNoDifference))]);
        }
        for line in difference.lines() {
            let role = match line.as_bytes().first() {
                _ if line.starts_with("+++") || line.starts_with("---") => Role::Strong,
                Some(b'+') => Role::Good,
                Some(b'-') => Role::Bad,
                Some(b'@') => Role::Accent,
                _ => Role::Plain,
            };
            text.row(vec![span(line, role)]);
        }
    } else if let Some(editors) = shown["editors"].as_array() {
        if editors.is_empty() {
            text.row(vec![dim(locale.t(M::ProjectNoEditor))]);
            text.row(vec![span("/ide install", Role::Accent)]);
        }
        for editor in editors.iter().filter_map(Value::as_str) {
            text.row(vec![plain(editor)]);
        }
    } else if let Some(editor) = shown["opened"].as_str() {
        text.row(vec![plain(locale.t(M::DeskOpened { editor }))]);
    } else if shown["installed"].is_string() {
        text.row(vec![plain(locale.t(M::ProjectEditorInstalled))]);
    } else if let Some(files) = shown["files"].as_array() {
        if files.is_empty() {
            text.row(vec![dim(locale.t(M::DeskNoFiles))]);
        }
        for file in files.iter().filter_map(Value::as_str) {
            text.row(vec![plain(file)]);
        }
    } else if let Some(turns) = shown["turns"].as_array() {
        if turns.is_empty() {
            text.row(vec![dim(locale.t(M::DeskNoChanges))]);
        }
        for turn in turns {
            text.row(vec![
                span(format!("/rewind {}", turn["count"]), Role::Accent),
                plain(format!("  {}", turn["text"].as_str().unwrap_or_default())),
            ]);
            for path in turn["paths"].as_array().into_iter().flatten() {
                text.row(vec![dim(format!(
                    "  {}",
                    path.as_str().unwrap_or_default()
                ))]);
            }
        }
    } else if let Some(restored) = shown["restored"].as_array() {
        text.row(vec![plain(locale.t(if restored.is_empty() {
            M::DeskNoChanges
        } else {
            M::DeskRestored
        }))]);
        for path in restored.iter().filter_map(Value::as_str) {
            text.row(vec![dim(format!("  {path}"))]);
        }
    } else if shown["plugins"].is_array() {
        text = ProjectPlugins::shown(locale, &shown["plugins"]);
    } else {
        text = Present::record(&shown["record"]);
    }
    text
}
