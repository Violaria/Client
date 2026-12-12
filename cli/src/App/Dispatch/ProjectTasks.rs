//! The task list of the project in the current directory.
use crate::{
    App::{Arguments::Value, Commands::TaskOperation},
    Locale, Output,
    Present::{self, Dim, Plain, Text},
    Transport::{Failure, Result},
};
use ArmillaryClientCore::Project::Tasks::{Status, Task, Tasks};
use clap::ArgMatches;
use serde_json::{Value, json};

fn Fault(Error: impl std::fmt::Display) -> Failure {
    Failure::New("Project.Command", Error.to_string())
}
pub(in crate::App) fn Execute(
    Operation: TaskOperation,
    Arguments: &ArgMatches,
    Locale: &Locale,
    JsonMode: bool,
) -> Result<()> {
    let Root = std::env::current_dir()
        .and_then(|Directory| Directory.canonicalize())
        .map_err(Fault)?;
    let Tasks = Tasks::Of(&crate::App::State::StateHome()?, &Root);
    let Id = || -> Result<u64> { Value(Arguments, "Id")?.parse().map_err(Fault) };
    let Named = |Name: &str| Arguments.get_one::<String>(Name).cloned();
    let Result: Value = match Operation {
        TaskOperation::Path => {
            Output::Line(Tasks.Path().display());
            return Ok(());
        }
        TaskOperation::List => json!(Tasks.List().map_err(Fault)?),
        TaskOperation::Get => json!([Tasks.Get(Id()?).map_err(Fault)?]),
        TaskOperation::Create => {
            let Description = match Named("Description") {
                Some(Description) => Description,
                None => String::new(),
            };
            json!([Tasks
                .Create(Value(Arguments, "Subject")?, &Description)
                .map_err(Fault)?])
        }
        TaskOperation::Update => {
            let mut Fields = serde_json::Map::new();
            for Name in ["Subject", "Description", "Status"] {
                if let Some(Text) = Named(Name) {
                    Fields.insert(Name.into(), json!(Text));
                }
            }
            let Changed = Tasks.Update(Id()?, &Value::Object(Fields)).map_err(Fault)?;
            if Changed.get("Deleted").is_some() {
                json!([])
            } else {
                json!([Changed])
            }
        }
    };
    if JsonMode {
        Output::Line(serde_json::to_string_pretty(&Result).map_err(Fault)?);
    } else {
        let Items: Vec<Task> = serde_json::from_value(Result).map_err(Fault)?;
        Output::Show(&Rows(Locale, &Items));
    }
    Ok(())
}
/// One row per task: its number, its state and its subject, then what it waits for.
pub(super) fn Rows(Locale: &Locale, Tasks: &[Task]) -> Text {
    let mut Text = Text::default();
    for Task in Tasks {
        let mut Row = vec![Dim(format!("{:>3}  ", Task.Id))];
        Row.extend(Present::State(
            Locale,
            match Task.Status {
                Status::Pending => "Pending",
                Status::InProgress => "Running",
                Status::Completed => "Completed",
            },
        ));
        Row.push(Plain(format!("  {}", Task.Subject)));
        if !Task.BlockedBy.is_empty() {
            let Blocking: Vec<_> = Task.BlockedBy.iter().map(u64::to_string).collect();
            Row.push(Dim(format!("  ← {}", Blocking.join(", "))));
        }
        Text.Row(Row);
        if !Task.Description.is_empty() {
            Text.Row(vec![Dim(format!("     {}", Task.Description))]);
        }
    }
    Text
}
