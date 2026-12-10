//! Commands entered by the operator in a local project.
use super::{Invocation, project::Conversation, projectHost, projectPreview};
use crate::{
    messages::Message as M,
    output,
    present::{self, Role, Text, dim, plain, span},
    transport::{Failure, Result},
};
use armillaryProject::{Decision, Project, tasks::Tasks};
use armillaryProtocol::ToolCall;
use serde_json::{Value, json};
use std::{io::IsTerminal, path::Path};

const COMMANDS: &[&str] = &[
    "/add-dir",
    "/auto",
    "/brief",
    "/btw",
    "/buddy",
    "/commit",
    "/commit-push-pr",
    "/context",
    "/diff",
    "/files",
    "/force-snip",
    "/help",
    "/ide",
    "/init",
    "/init-verifiers",
    "/model",
    "/peers",
    "/plan",
    "/plugin",
    "/pr_comments",
    "/reload-plugins",
    "/rewind",
    "/skills",
    "/subscribe-pr",
    "/tasks",
    "/torch",
    "/worktree",
    "/workflows",
];
fn fault(e: impl std::fmt::Display) -> Failure {
    Failure::new("project.command", e.to_string())
}
/// What the operator's line asks for.
pub(super) enum Outcome {
    /// The command is complete.
    Done,
    /// A question beside the conversation.
    Aside(String),
    /// A turn that starts with these texts.
    Prompt(Vec<String>),
    /// The line is a message.
    Message,
}
/// Keeps an observation for the next message, dropping the oldest beyond 32.
fn observe(updates: &mut Vec<Value>, value: Value) {
    if updates.len() >= 32 {
        updates.remove(0);
    }
    updates.push(value);
}
/// Shows a result: as fields at a terminal, else as JSON.
fn show(value: &Value) -> Result<Outcome> {
    if std::io::stdout().is_terminal() {
        output::show(&present::record(value));
    } else {
        output::line(serde_json::to_string_pretty(value).map_err(fault)?);
    }
    Ok(Outcome::Done)
}
/// The state a switch command asks for: the named one, else the other one.
fn switched(current: bool, words: &[&str]) -> Result<bool> {
    match words {
        [] => Ok(!current),
        ["on"] => Ok(true),
        ["off"] => Ok(false),
        _ => Err(fault("Expected on or off")),
    }
}
fn announce(inv: &Invocation<'_>, mode: M<'static>, on: bool) -> Outcome {
    let mode = inv.locale.t(mode);
    output::notice(inv.locale.t(if on {
        M::ProjectSwitchOn { mode: &mode }
    } else {
        M::ProjectSwitchOff { mode: &mode }
    }));
    Outcome::Done
}
/// A line that starts like a command: a slash and one word.
fn commandName(line: &str) -> Option<&str> {
    let name = line.split_whitespace().next()?;
    let rest = name.strip_prefix('/')?;
    (!rest.is_empty()
        && rest
            .chars()
            .all(|letter| letter.is_alphanumeric() || matches!(letter, '-' | '_' | ':' | '.')))
    .then_some(name)
}

pub(super) async fn command(
    inv: &Invocation<'_>,
    project: &mut Project,
    state: &mut Conversation<'_>,
    line: &str,
) -> Result<Outcome> {
    let line = line.trim();
    let Some(name) = commandName(line) else {
        return Ok(Outcome::Message);
    };
    let rest = line[name.len()..].trim();
    if let Some(texts) = project.prompt(name, rest).await.map_err(fault)? {
        return Ok(Outcome::Prompt(texts));
    }
    let words: Vec<_> = rest.split_whitespace().collect();
    match name {
        "/auto" => {
            state.auto = switched(state.auto, &words)?;
            Ok(announce(inv, M::ProjectModeAuto, state.auto))
        }
        "/brief" => {
            state.brief = switched(state.brief, &words)?;
            Ok(announce(inv, M::ProjectModeBrief, state.brief))
        }
        "/plan" => {
            project.planning = switched(project.planning, &words)?;
            Ok(announce(inv, M::ProjectModePlan, project.planning))
        }
        "/btw" if !rest.is_empty() => Ok(Outcome::Aside(rest.into())),
        "/diff" => {
            difference(inv, project, &words).await?;
            Ok(Outcome::Done)
        }
        "/help" => {
            output::line(COMMANDS.join("  "));
            let own: Vec<_> = project
                .library
                .commands()
                .map(|(name, _)| format!("/{name}"))
                .collect();
            if !own.is_empty() {
                output::line(own.join("  "));
            }
            Ok(Outcome::Done)
        }
        "/skills" if words.is_empty() => {
            skills(project);
            Ok(Outcome::Done)
        }
        "/plugin" => {
            plugin(inv, project, &words).await?;
            Ok(Outcome::Done)
        }
        "/reload-plugins" if words.is_empty() => {
            project.reload();
            skills(project);
            Ok(Outcome::Done)
        }
        "/ide" => {
            editor(inv, project, state, &words).await?;
            Ok(Outcome::Done)
        }
        "/torch" if words.is_empty() => {
            let found = project.torch().await.map_err(fault)?;
            observe(&mut state.updates, json!({"torch":found}));
            show(&found)
        }
        "/tasks" => {
            let tasks = Tasks::of(&crate::app::state::stateHome()?, project.origin())
                .list()
                .map_err(fault)?;
            output::show(&super::projectTasks::rows(inv.locale, &tasks));
            Ok(Outcome::Done)
        }
        _ => show(&report(inv, project, name, rest, &words).await?),
    }
}

/// The commands whose result is a record.
async fn report(
    inv: &Invocation<'_>,
    project: &mut Project,
    name: &str,
    rest: &str,
    words: &[&str],
) -> Result<Value> {
    match (name, words) {
        ("/buddy", words) => {
            super::projectBuddy::command(&crate::app::state::stateHome()?, words).map_err(fault)
        }
        ("/peers", []) => project.peers().map_err(fault),
        ("/context", []) => Ok(project.dialogue.inspect()),
        ("/files", []) => Ok(project.files()),
        ("/add-dir", [_, ..]) => project.addDirectory(Path::new(rest)).map_err(fault),
        ("/workflows", []) => projectHost::workflows(inv).await,
        ("/rewind", words) => {
            let turn = match words {
                [turn] => turn.parse().map_err(fault)?,
                [] => project
                    .changes()
                    .last()
                    .map(|change| change.turn)
                    .ok_or_else(|| fault("No file was changed in this conversation"))?,
                _ => return Err(fault("Usage: /rewind [TURN]")),
            };
            project.rewind(turn).map_err(fault)
        }
        ("/worktree", words) => worktree(inv, project, words).await,
        ("/force-snip", [keep]) => {
            let keep = keep
                .parse::<usize>()
                .ok()
                .filter(|n| *n <= 64)
                .ok_or_else(|| fault("Expected 0 to 64 retained turns"))?;
            project.dialogue.keep(keep).map_err(fault)
        }
        ("/subscribe-pr", words) => subscribe(inv, project, words).await,
        _ if COMMANDS.contains(&name) => Err(fault(format!("Unexpected arguments of {name}"))),
        _ => Err(Failure::new("project.unknownCommand", name)),
    }
}

async fn subscribe(inv: &Invocation<'_>, project: &mut Project, words: &[&str]) -> Result<Value> {
    let arguments = match *words {
        [] | ["list"] => json!({"action":"list"}),
        ["stop", id] => json!({"action":"stop","id":id}),
        [spec] => {
            let (repo, num) = spec
                .rsplit_once('#')
                .ok_or_else(|| fault("Expected owner/repository#NUMBER"))?;
            let n = num.parse::<u64>().map_err(fault)?;
            json!({"action":"start","repository":repo,"number":n,"seconds":1800})
        }
        _ => {
            return Err(fault(
                "Usage: /subscribe-pr owner/repository#NUMBER | list | stop ID",
            ));
        }
    };
    act(inv, project, "SubscribePR", arguments).await
}

/// Enters a worktree, or leaves the one the conversation is in.
async fn worktree(inv: &Invocation<'_>, project: &mut Project, words: &[&str]) -> Result<Value> {
    let (name, arguments) = match *words {
        [] if project.worktree().is_some() => {
            return Ok(json!({"worktree":project.root,"project":project.origin()}));
        }
        [] => ("EnterWorktree", json!({})),
        ["leave"] | ["leave", "keep"] => ("ExitWorktree", json!({"action":"keep"})),
        ["leave", "remove"] => ("ExitWorktree", json!({"action":"remove"})),
        ["leave", "remove", "discard"] => (
            "ExitWorktree",
            json!({"action":"remove","discardChanges":true}),
        ),
        [name] => ("EnterWorktree", json!({"name":name})),
        _ => {
            return Err(fault(
                "Usage: /worktree [NAME] | leave [keep | remove [discard]]",
            ));
        }
    };
    act(inv, project, name, arguments).await
}

/// Calls a project tool in the operator's name.
async fn act(
    inv: &Invocation<'_>,
    project: &mut Project,
    name: &str,
    arguments: Value,
) -> Result<Value> {
    let id = uuid::Uuid::new_v4().to_string();
    let call = ToolCall {
        id: id.clone(),
        name: name.into(),
        arguments,
    };
    let action = project.prepare(&call).map_err(fault)?;
    project
        .resolve(
            &crate::app::state::stateHome()?,
            inv.submissionScope,
            &id,
            &call,
            action,
            Decision::Operator,
        )
        .await
        .map_err(fault)
}

/// Shows the skills and commands of the conversation, and those that could not be read.
fn skills(project: &Project) {
    let mut text = Text::default();
    for (name, skill) in project.library.commands() {
        let mut row = vec![span(format!("/{name}"), Role::Accent)];
        if let Some(hint) = &skill.argumentHint {
            row.push(plain(format!(" {hint}")));
        }
        row.push(dim(format!("  {}", skill.description)));
        text.row(row);
    }
    for problem in &project.library.problems {
        text.row(vec![span("✗ ", Role::Bad), plain(problem)]);
    }
    output::show(&text);
}

async fn plugin(inv: &Invocation<'_>, project: &mut Project, words: &[&str]) -> Result<()> {
    use crate::app::commands::PluginOperation as P;
    let (operation, named) = match *words {
        [] | ["list"] => (P::List, None),
        ["validate", path] => (P::Validate, Some(path)),
        ["install", source] => (P::Install, Some(source)),
        ["uninstall", name] => (P::Uninstall, Some(name)),
        ["enable", name] => (P::Enable, Some(name)),
        ["disable", name] => (P::Disable, Some(name)),
        ["disable"] => (P::Disable, None),
        ["update", name] => (P::Update, Some(name)),
        _ => {
            return Err(fault(
                "Usage: /plugin [list | validate PATH | install SOURCE | uninstall NAME | enable NAME | disable [NAME] | update NAME]",
            ));
        }
    };
    let mut result = super::projectPlugins::run(operation, named).await?;
    if super::projectPlugins::changes(operation) {
        project.reload();
        result = super::projectPlugins::run(P::List, None).await?;
    }
    output::show(&super::projectPlugins::shown(inv.locale, &result));
    Ok(())
}

/// Installs the extension the Host distributes in the editor that `program` starts.
async fn install(inv: &Invocation<'_>, program: &str) -> Result<()> {
    let failed = |error: String| Failure::new("project.editorInstall", error);
    let directory = tempfile::tempdir().map_err(fault)?;
    let package = crate::app::update::offered(inv.server, "vscode")
        .await?
        .fetch(inv.server, directory.path())
        .await?;
    // The editor tells an extension by the ending of its name.
    let file = directory.path().join("armillary.vsix");
    package.persist(&file).map_err(fault)?;
    let mut command = if cfg!(windows) {
        let mut command = tokio::process::Command::new("cmd");
        command.args(["/C", program]);
        command
    } else {
        tokio::process::Command::new(program)
    };
    let said = command
        .arg("--install-extension")
        .arg(&file)
        .output()
        .await
        .map_err(|error| failed(error.to_string()))?;
    if !said.status.success() {
        return Err(failed(
            String::from_utf8_lossy(&said.stderr).trim().to_owned(),
        ));
    }
    output::notice(inv.locale.t(M::ProjectEditorInstalled));
    Ok(())
}
/// Connects the conversation to the operator's editor, or shows a file in it.
async fn editor(
    inv: &Invocation<'_>,
    project: &Project,
    state: &mut Conversation<'_>,
    words: &[&str],
) -> Result<()> {
    use super::projectEditor::Editor;
    match *words {
        ["off"] => {
            state.editor = None;
            output::notice(inv.locale.t(M::ProjectEditorOff));
        }
        ["install"] => install(inv, "code").await?,
        ["install", program] => install(inv, program).await?,
        ["open", place] => {
            let editor = state
                .editor
                .as_ref()
                .ok_or_else(|| fault("Connect an editor with /ide first"))?;
            let (file, line) = match place.rsplit_once(':') {
                Some((file, line)) if line.parse::<u64>().is_ok() => (file, line.parse().ok()),
                _ => (place, None),
            };
            editor.open(&project.root.join(file), line).await?;
        }
        [] | [_] => {
            let found = Editor::around(&project.root).await?;
            let chosen = found.iter().find(|editor| {
                words
                    .first()
                    .is_none_or(|name| editor.editor.eq_ignore_ascii_case(name))
            });
            let chosen = chosen.ok_or_else(|| {
                Failure::new(
                    "project.editor",
                    found
                        .iter()
                        .map(|editor| editor.editor.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                )
            })?;
            output::notice(inv.locale.t(M::ProjectEditorOn {
                editor: &chosen.editor,
            }));
            state.editor = Some(chosen.clone());
        }
        _ => {
            return Err(fault(
                "Usage: /ide [NAME | off | open FILE[:LINE] | install [PROGRAM]]",
            ));
        }
    }
    Ok(())
}

/// Shows the uncommitted changes, or with `turns` those of each turn of the conversation.
async fn difference(inv: &Invocation<'_>, project: &Project, words: &[&str]) -> Result<()> {
    let mut text = Text::default();
    match words {
        [] => {
            let shown = project
                .git(&["diff", "--no-color", "--no-ext-diff", "HEAD"])
                .await
                .map_err(fault)?;
            for line in shown.lines() {
                text.row(vec![match line.as_bytes().first() {
                    Some(b'+') => span(line, Role::Good),
                    Some(b'-') => span(line, Role::Bad),
                    Some(b'@') => span(line, Role::Accent),
                    _ => plain(line),
                }]);
            }
        }
        ["turns"] => {
            for change in project.changes() {
                let turn = change.turn.to_string();
                text.row(vec![
                    span(inv.locale.t(M::ProjectTurn { turn: &turn }), Role::Strong),
                    plain(format!("  {}", change.path.display())),
                ]);
                let before = match &change.before {
                    Some(before) => before,
                    None => "",
                };
                projectPreview::difference(
                    &mut text,
                    &projectPreview::compare(before, &change.after),
                );
            }
        }
        _ => return Err(fault("Usage: /diff [turns]")),
    }
    output::show(&text);
    Ok(())
}

/// What a watch found, as one line.
fn watched(locale: &crate::Locale, event: &Value) -> String {
    let source = &event["source"];
    let place = match source["repository"].as_str() {
        Some(repository) => format!("{repository}#{}", source["pullRequest"]),
        None => source
            .as_object()
            .and_then(|source| source.values().find_map(Value::as_str))
            .unwrap_or_default()
            .to_owned(),
    };
    if let Some(error) = event["error"].as_str() {
        return format!("{place}  {error}");
    }
    if event["status"] == "expired" {
        return locale.t(M::ProjectWatchEnded { place: &place });
    }
    let found = &event["changed"];
    let Some(checks) = found["checks"].as_array() else {
        return locale.t(M::ProjectWatchChanged { place: &place });
    };
    // A check run says when it is over; a commit status says what it is.
    let over = checks
        .iter()
        .filter(|check| {
            check["status"] == "COMPLETED"
                || check["state"]
                    .as_str()
                    .is_some_and(|state| !["PENDING", "EXPECTED"].contains(&state))
        })
        .count();
    let failed = checks
        .iter()
        .filter(|check| {
            ["FAILURE", "ERROR", "TIMED_OUT", "STARTUP_FAILURE"]
                .iter()
                .any(|word| check["conclusion"] == *word || check["state"] == *word)
        })
        .count();
    locale.t(M::ProjectWatchPull {
        place: &place,
        state: found["state"].as_str().unwrap_or_default(),
        over: &over.to_string(),
        checks: &checks.len().to_string(),
        failed: &failed.to_string(),
        reviews: &found["reviews"].to_string(),
        comments: &found["comments"].to_string(),
    })
}

pub(super) async fn input(
    inv: &Invocation<'_>,
    reader: &mut super::project::Input,
    project: &mut Project,
    updates: &mut Vec<Value>,
) -> Result<String> {
    use tokio::io::AsyncBufReadExt;
    let prompt = || {
        output::prompt(format!(
            "{}> ",
            inv.locale.t(crate::messages::Message::ProjectMessage)
        ))
    };
    prompt();
    let mut bytes = Vec::new();
    loop {
        tokio::select! {
            res=reader.read_until(b'\n',&mut bytes)=>{
                res.map_err(fault)?;
                let text=String::from_utf8(bytes).map_err(fault)?;
                return Ok(text.trim_end_matches(['\r','\n']).to_owned());
            }
            Some(event)=project.watches.event()=>{
                output::notice(format!("\n{}", watched(inv.locale, &event)));
                observe(updates, event);
                prompt();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commandsAreASlashAndOneWord() {
        for (line, expected) in [
            ("/plan off", Some("/plan")),
            ("/pr_comments", Some("/pr_comments")),
            ("/usr/bin/env fails", None),
            ("/", None),
            ("plan", None),
            ("", None),
        ] {
            assert_eq!(commandName(line), expected, "{line}");
        }
    }
}
