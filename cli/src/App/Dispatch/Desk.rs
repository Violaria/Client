//! The commands of the terminal interface that work on the folder it was
//! started in, on this device.
use super::{
    ProjectBuddy,
    ProjectEditor::{self, Editor},
    ProjectImport, ProjectPlugins,
};
use crate::{
    App::State::{ConfigHome, StateHome},
    Locale,
    Messages::Message as M,
    Present::{self, Dim, Plain, Role, Span, Text},
    Transport::{Failure, Result},
};
use ArmillaryClientCore::Project::{FolderWorkspace::Folder, Project};
use serde_json::{Value, json};
use std::path::Path;

/// The commands, as the interface suggests them.
pub(crate) const Commands: [(&str, M<'static>); 13] = [
    ("/diff", M::DeskDifference),
    ("/rewind", M::DeskRewind),
    ("/files", M::DeskFiles),
    ("/commit", M::DeskCommit),
    ("/commit-push-pr", M::DeskPullRequest),
    ("/pr_comments", M::DeskComments),
    ("/init", M::DeskInstructions),
    ("/init-verifiers", M::DeskVerifiers),
    ("/import", M::DeskImport),
    ("/plugin", M::DeskPlugins),
    ("/ide", M::DeskEditors),
    ("/torch", M::DeskTorch),
    ("/buddy", M::DeskBuddy),
];

/// The operator's companion, as it greets them.
pub(crate) fn Greeting() -> Option<String> {
    let Home = StateHome().ok()?;
    // A companion that cannot be read stays away.
    ProjectBuddy::Greeting(&Home).ok().flatten()
}
/// One turn of the Session shown: what the person wrote and what it changed.
pub(crate) struct Turn {
    pub Text: String,
    /// The calls that changed files, with the paths.
    pub Changes: Vec<(String, String)>,
    /// The files that were read or changed.
    pub Files: Vec<String>,
}
/// The turns of a Session, oldest first.
pub(crate) fn Turns(Snapshot: Option<&Value>) -> Vec<Turn> {
    let mut Turns: Vec<Turn> = Vec::new();
    let Messages = Snapshot.and_then(|Snapshot| Snapshot["Messages"].as_array());
    for Message in Messages.into_iter().flatten() {
        let Blocks = Message["Blocks"].as_array().into_iter().flatten();
        if Message["Role"] == "User" {
            Turns.push(Turn {
                Text: Blocks
                    .filter_map(|Block| Block["Text"].as_str())
                    .flat_map(str::lines)
                    .next()
                    .unwrap_or_default()
                    .to_owned(),
                Changes: Vec::new(),
                Files: Vec::new(),
            });
            continue;
        }
        let Some(Turn) = Turns.last_mut() else {
            continue;
        };
        for Call in Blocks.map(|Block| &Block["ToolCall"]) {
            let (Some(Id), Some(Name), Some(Path)) = (
                Call["Id"].as_str(),
                Call["Name"].as_str(),
                Call["Arguments"]["Path"].as_str(),
            ) else {
                continue;
            };
            let Changes = matches!(Name, "Write" | "Edit" | "NotebookEdit");
            if Changes {
                Turn.Changes.push((Id.into(), Path.into()));
            }
            if Changes || matches!(Name, "Read" | "InspectFile") {
                Turn.Files.push(Path.into());
            }
        }
    }
    Turns
}
/// Takes back the file changes of the last turns, or lists the turns that changed files.
fn Rewind(Path: &str, Words: &[&str], Turns: &[Turn]) -> Result<Value> {
    let Failed = |Error: std::io::Error| Failure::New("Folder.Rewind", Error.to_string());
    let Count = match Words {
        [] => {
            return Ok(json!({"Turns":Turns
                .iter()
                .rev()
                .enumerate()
                .filter(|(_, Turn)| !Turn.Changes.is_empty())
                .map(|(Index, Turn)| {
                    let mut Paths: Vec<_> = Turn.Changes.iter().map(|(_, Path)| Path).collect();
                    Paths.sort();
                    Paths.dedup();
                    json!({"Count":Index + 1,"Text":Turn.Text,"Paths":Paths})
                })
                .collect::<Vec<_>>()}));
        }
        [Count] => Count.parse::<usize>().ok().filter(|Count| *Count > 0),
        _ => None,
    }
    .ok_or_else(|| Failure::New("Argument.Invalid", "Usage: /rewind [TURNS]"))?;
    let Calls: Vec<_> = Turns[Turns.len().saturating_sub(Count)..]
        .iter()
        .flat_map(|Turn| Turn.Changes.iter().map(|(Call, _)| Call.clone()))
        .collect();
    let State = StateHome()?;
    let Restored = Folder::Open(Path::new(Path))
        .and_then(|Folder| Folder.Rewind(&State, &Calls))
        .map_err(Failed)?;
    Ok(json!({ "Restored": Restored }))
}

/// What a command came to: `{"message"}` for the model, `{"shown"}` for the
/// person, or nothing when the folder has no such command.
pub(crate) async fn Run(
    Server: &str,
    Path: &str,
    Line: &str,
    Turns: &[Turn],
) -> Result<Option<Value>> {
    let Failed = |Error: std::io::Error| Failure::New("Folder.Command", Error.to_string());
    let (Name, Rest) = crate::Present::FirstWord(Line);
    let Rest = Rest.trim();
    let Words: Vec<_> = Rest.split_whitespace().collect();
    let mut Project = Project::Open(Path::new(Path)).map_err(Failed)?;
    Project.LoadSkills(&ConfigHome()?);
    if let Some(Texts) = Project.Prompt(Name, Rest).await.map_err(Failed)? {
        return Ok(Some(json!({"Message":Texts.join("\n\n")})));
    }
    let Shown = match Name {
        "/diff" => {
            let mut Args = vec!["diff", "--no-color", "--no-ext-diff"];
            if Words.is_empty() {
                Args.push("HEAD");
            }
            Args.extend(&Words);
            json!({"Difference":Project.Git(&Args).await.map_err(Failed)?})
        }
        "/rewind" => Rewind(Path, &Words, Turns)?,
        "/files" => {
            let mut Files: Vec<_> = Turns.iter().flat_map(|Turn| &Turn.Files).collect();
            Files.sort();
            Files.dedup();
            json!({ "Files": Files })
        }
        "/torch" => json!({"Record":Project.Torch().await.map_err(Failed)?}),
        "/buddy" => json!({"Record":ProjectBuddy::Command(&StateHome()?, &Words).map_err(Failed)?}),
        "/plugin" => json!({"Plugins":ProjectPlugins::Command(&Words).await?}),
        "/import" => ProjectImport::Command(&Project.Root, &Words)?,
        "/ide" if Words.first() == Some(&"Install") => {
            let Program = Words.get(1).map_or("Code", |Value| *Value);
            ProjectEditor::Install(Server, Program).await?;
            json!({"Installed":Program})
        }
        "/ide" if Words.first() == Some(&"Open") && Words.len() > 1 => {
            let Place = Rest["Open".len()..].trim();
            let (File, At) = match Place.rsplit_once(':') {
                Some((File, Line)) if Line.parse::<u64>().is_ok() => (File, Line.parse().ok()),
                _ => (Place, None),
            };
            let Editors = Editor::Around(&Project.Root).await?;
            let Editor = Editors.first().ok_or_else(|| {
                Failure::New("Project.Failed", "No editor holds this folder open")
            })?;
            Editor.Open(&Project.Root.join(File), At).await?;
            json!({"Opened":Editor.Editor})
        }
        "/ide" => {
            let Editors = Editor::Around(&Project.Root).await?;
            json!({"Editors":Editors.iter().map(|Editor| &Editor.Editor).collect::<Vec<_>>()})
        }
        _ => return Ok(None),
    };
    Ok(Some(json!({ "Shown": Shown })))
}

/// What a command shows, laid out.
pub(crate) fn Page(Locale: &Locale, Shown: &Value) -> Text {
    let mut Text = Text::default();
    if let Some(Difference) = Shown["Difference"].as_str() {
        if Difference.is_empty() {
            Text.Row(vec![Dim(Locale.T(M::ProjectNoDifference))]);
        }
        for Line in Difference.lines() {
            let Role = match Line.as_bytes().first() {
                _ if Line.starts_with("+++") || Line.starts_with("---") => Role::Strong,
                Some(b'+') => Role::Good,
                Some(b'-') => Role::Bad,
                Some(b'@') => Role::Accent,
                _ => Role::Plain,
            };
            Text.Row(vec![Span(Line, Role)]);
        }
    } else if let Some(Editors) = Shown["Editors"].as_array() {
        if Editors.is_empty() {
            Text.Row(vec![Dim(Locale.T(M::ProjectNoEditor))]);
            Text.Row(vec![Span("/ide install", Role::Accent)]);
        }
        for Editor in Editors.iter().filter_map(Value::as_str) {
            Text.Row(vec![Plain(Editor)]);
        }
    } else if let Some(Editor) = Shown["Opened"].as_str() {
        Text.Row(vec![Plain(Locale.T(M::DeskOpened { Editor }))]);
    } else if Shown["Installed"].is_string() {
        Text.Row(vec![Plain(Locale.T(M::ProjectEditorInstalled))]);
    } else if let Some(Files) = Shown["Files"].as_array() {
        if Files.is_empty() {
            Text.Row(vec![Dim(Locale.T(M::DeskNoFiles))]);
        }
        for File in Files.iter().filter_map(Value::as_str) {
            Text.Row(vec![Plain(File)]);
        }
    } else if let Some(Turns) = Shown["Turns"].as_array() {
        if Turns.is_empty() {
            Text.Row(vec![Dim(Locale.T(M::DeskNoChanges))]);
        }
        for Turn in Turns {
            Text.Row(vec![
                Span(format!("/rewind {}", Turn["Count"]), Role::Accent),
                Plain(format!("  {}", crate::Present::OptionalText(&Turn["Text"]))),
            ]);
            for Path in Turn["Paths"].as_array().into_iter().flatten() {
                Text.Row(vec![Dim(format!(
                    "  {}",
                    crate::Present::OptionalText(Path)
                ))]);
            }
        }
    } else if let Some(Restored) = Shown["Restored"].as_array() {
        Text.Row(vec![Plain(Locale.T(if Restored.is_empty() {
            M::DeskNoChanges
        } else {
            M::DeskRestored
        }))]);
        for Path in Restored.iter().filter_map(Value::as_str) {
            Text.Row(vec![Dim(format!("  {Path}"))]);
        }
    } else if let Some(Rows) = Shown["Import"].as_array() {
        Text = ProjectImport::Shown(Locale, Rows);
    } else if Shown["Plugins"].is_array() {
        Text = ProjectPlugins::Shown(Locale, &Shown["Plugins"]);
    } else {
        Text = Present::Record(&Shown["Record"]);
    }
    Text
}
