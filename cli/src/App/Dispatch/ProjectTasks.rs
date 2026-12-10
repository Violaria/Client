//! The task list of the project in the current directory.
use crate::{
    Locale,
    App::{Arguments::value, Commands::TaskOperation},
    Output,
    Present::{self, Text, dim, plain},
    Transport::{Failure, Result},
};
use ArmillaryProject::Tasks::{Status, Task, Tasks};
use clap::ArgMatches;
use serde_json::{Value, json};

fn fault(error: impl std::fmt::Display) -> Failure {
    Failure::new("project.command", error.to_string())
}
pub(in crate::App) fn execute(
    operation: TaskOperation,
    arguments: &ArgMatches,
    locale: &Locale,
    jsonMode: bool,
) -> Result<()> {
    let root = std::env::current_dir()
        .and_then(|directory| directory.canonicalize())
        .map_err(fault)?;
    let tasks = Tasks::of(&crate::App::State::stateHome()?, &root);
    let id = || -> Result<u64> { value(arguments, "id")?.parse().map_err(fault) };
    let named = |name: &str| arguments.get_one::<String>(name).cloned();
    let result: Value = match operation {
        TaskOperation::Path => {
            Output::line(tasks.path().display());
            return Ok(());
        }
        TaskOperation::List => json!(tasks.list().map_err(fault)?),
        TaskOperation::Get => json!([tasks.get(id()?).map_err(fault)?]),
        TaskOperation::Create => {
            let description = match named("description") {
                Some(description) => description,
                None => String::new(),
            };
            json!([tasks
                .create(value(arguments, "subject")?, &description)
                .map_err(fault)?])
        }
        TaskOperation::Update => {
            let mut fields = serde_json::Map::new();
            for name in ["subject", "description", "status"] {
                if let Some(text) = named(name) {
                    fields.insert(name.into(), json!(text));
                }
            }
            let changed = tasks.update(id()?, &Value::Object(fields)).map_err(fault)?;
            if changed.get("deleted").is_some() {
                json!([])
            } else {
                json!([changed])
            }
        }
    };
    if jsonMode {
        Output::line(serde_json::to_string_pretty(&result).map_err(fault)?);
    } else {
        let items: Vec<Task> = serde_json::from_value(result).map_err(fault)?;
        Output::show(&rows(locale, &items));
    }
    Ok(())
}
/// One row per task: its number, its state and its subject, then what it waits for.
pub(super) fn rows(locale: &Locale, tasks: &[Task]) -> Text {
    let mut text = Text::default();
    for task in tasks {
        let mut row = vec![dim(format!("{:>3}  ", task.id))];
        row.extend(Present::state(
            locale,
            match task.status {
                Status::Pending => "pending",
                Status::InProgress => "running",
                Status::Completed => "completed",
            },
        ));
        row.push(plain(format!("  {}", task.subject)));
        if !task.blockedBy.is_empty() {
            let blocking: Vec<_> = task.blockedBy.iter().map(u64::to_string).collect();
            row.push(dim(format!("  ← {}", blocking.join(", "))));
        }
        text.row(row);
        if !task.description.is_empty() {
            text.row(vec![dim(format!("     {}", task.description))]);
        }
    }
    text
}
