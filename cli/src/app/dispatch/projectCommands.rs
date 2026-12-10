//! Commands entered by the operator in a local project.
use super::{Invocation, project::Conversation, projectHost, projectPreview};
use crate::{
    messages::Message as M,
    output,
    present::{self, Role, Text, plain, span},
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
    "/init",
    "/init-verifiers",
    "/model",
    "/peers",
    "/plan",
    "/pr_comments",
    "/rewind",
    "/subscribe-pr",
    "/tasks",
    "/torch",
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
/// A line that starts like a command: a slash and one lowercase word.
fn commandName(line: &str) -> Option<&str> {
    let name = line.split_whitespace().next()?;
    let rest = name.strip_prefix('/')?;
    (!rest.is_empty()
        && rest
            .chars()
            .all(|letter| letter.is_ascii_lowercase() || matches!(letter, '-' | '_')))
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
            Ok(Outcome::Done)
        }
        "/torch" if words.is_empty() => {
            let found = project.torch().await.map_err(fault)?;
            observe(&mut state.updates, json!({"torch":found}));
            show(&found)
        }
        "/tasks" => {
            let tasks = Tasks::of(&crate::app::state::stateHome()?, &project.root)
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
    let id = uuid::Uuid::new_v4().to_string();
    let call = ToolCall {
        id: id.clone(),
        name: "SubscribePR".into(),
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

pub(super) async fn input(
    inv: &Invocation<'_>,
    reader: &mut super::project::Input,
    project: &mut Project,
    updates: &mut Vec<Value>,
) -> Result<String> {
    use tokio::io::AsyncBufReadExt;
    output::prompt(format!(
        "{}> ",
        inv.locale.t(crate::messages::Message::ProjectMessage)
    ));
    let mut bytes = Vec::new();
    loop {
        tokio::select! {
            res=reader.read_until(b'\n',&mut bytes)=>{
                res.map_err(fault)?;
                let text=String::from_utf8(bytes).map_err(fault)?;
                return Ok(text.trim_end_matches(['\r','\n']).to_owned());
            }
            Some(event)=project.watches.event()=>{
                output::notice(&event);
                observe(updates, event);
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
