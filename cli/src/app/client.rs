//! This client itself: its installation, its connection and the failures it recorded.
use super::{
    commands::ClientOperation,
    completion,
    state::{settingsPath, stateHome},
    update,
};
use crate::{
    Locale,
    messages::Message as M,
    output,
    ports::ClientPort,
    present::{Role, Text, dim, plain, span},
    statistics::{self, Statistics},
    transport::{Failure, Result},
};
use clap::ArgMatches;
use serde_json::{Value, json};
use std::{
    io::IsTerminal,
    path::{Path, PathBuf},
};

/// What changed in each release, newest first.
pub(crate) const RELEASE_NOTES: &str = include_str!("../../../RELEASE-NOTES.md");
/// The time between two lines of the review.
const REVIEW_PACE: std::time::Duration = std::time::Duration::from_millis(300);
/// Failures kept.
const KEPT: usize = 200;

fn fault(error: impl std::fmt::Display) -> Failure {
    Failure::new("file.state", error.to_string())
}

pub(super) async fn execute(
    operation: ClientOperation,
    arguments: &ArgMatches,
    locale: &Locale,
    server: &str,
    keyFile: &Path,
    jsonMode: bool,
) -> Result<()> {
    match operation {
        ClientOperation::Completion => {
            output::text(completion::script(super::arguments::value(
                arguments, "shell",
            )?));
            Ok(())
        }
        ClientOperation::Statistics => {
            let days = super::arguments::value(arguments, "days")?;
            let span = days
                .parse::<u64>()
                .ok()
                .and_then(|days| days.checked_mul(statistics::DAY))
                .ok_or_else(|| Failure::new("argument.days", days))?;
            let now = statistics::now();
            let from = now.saturating_sub(span);
            let found = gathered(server, keyFile, (from, now)).await?;
            if jsonMode {
                output::line(json!(found));
            } else {
                output::show(&found.text(locale));
            }
            Ok(())
        }
        ClientOperation::Review => {
            let year = match arguments.get_one::<String>("year") {
                Some(year) => year
                    .parse()
                    .map_err(|_| Failure::new("argument.year", year.clone()))?,
                None => statistics::thisYear(),
            };
            let period = statistics::year(year, statistics::now())?;
            let found = gathered(server, keyFile, period).await?;
            if jsonMode {
                output::line(json!(found));
                return Ok(());
            }
            let animated = std::io::stdout().is_terminal();
            for row in found.review(locale, year).rows {
                let mut text = Text::default();
                text.row(row);
                output::show(&text);
                if animated {
                    tokio::time::sleep(REVIEW_PACE).await;
                }
            }
            Ok(())
        }
        ClientOperation::Update => {
            let found = update::check(server, !arguments.get_flag("check")).await?;
            if jsonMode {
                output::line(json!({"release":found.release,"state":found.name()}));
            } else {
                output::line(found.text(locale));
            }
            Ok(())
        }
        ClientOperation::ReleaseNotes => {
            if std::io::stdout().is_terminal() {
                let mut text = Text::default();
                crate::terminal::renderMarkdown(&mut text, RELEASE_NOTES);
                output::show(&text);
            } else {
                output::text(RELEASE_NOTES);
            }
            Ok(())
        }
        ClientOperation::Failures => {
            let mut failures = failures()?;
            failures.reverse();
            if jsonMode {
                output::line(json!(failures));
            } else {
                output::show(&list(&failures));
            }
            Ok(())
        }
        ClientOperation::Check => {
            let checks = inspect(server, keyFile).await;
            let passed = checks.iter().all(|check| check.state != "failed");
            if jsonMode {
                output::line(json!(checks.iter().map(Check::value).collect::<Vec<_>>()));
            } else {
                output::show(&report(locale, &checks));
            }
            if passed {
                return Ok(());
            }
            Err(Failure::new("client.check", "A check failed"))
        }
    }
}

async fn gathered(server: &str, keyFile: &Path, period: (u64, u64)) -> Result<Statistics> {
    let client = ClientPort::remote(server, keyFile).await?;
    let found = statistics::gather(&client, period.0, period.1).await;
    client.shutdown().await;
    found
}
fn failuresPath() -> Result<PathBuf> {
    Ok(stateHome()?.join("failures.json"))
}
fn failures() -> Result<Vec<Value>> {
    match std::fs::read(failuresPath()?) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(fault),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(fault(error)),
    }
}
/// Keeps a failure that ended a command, without its arguments.
pub(super) fn record(command: &str, error: &Failure) -> Result<()> {
    let path = failuresPath()?;
    let mut kept = failures()?;
    if kept.len() >= KEPT {
        kept.drain(..=kept.len() - KEPT);
    }
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(fault)?;
    kept.push(
        json!({"atUnixMs":time.as_millis() as u64,"version":env!("CARGO_PKG_VERSION"),
        "command":command,"code":error.code,"message":error.details}),
    );
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(fault)?;
    }
    crate::durable::replace(&path, &serde_json::to_vec(&kept).map_err(fault)?).map_err(fault)
}
fn list(failures: &[Value]) -> Text {
    let mut text = Text::default();
    for failure in failures {
        let mut row = Vec::new();
        for (name, role) in [
            ("command", Role::Plain),
            ("code", Role::Bad),
            ("message", Role::Dim),
        ] {
            if let Some(field) = failure[name].as_str() {
                row.push(span(field, role));
                row.push(plain("  "));
            }
        }
        text.row(row);
    }
    text
}

/// One thing this client needs or uses.
struct Check {
    name: &'static str,
    /// `completed`, `failed`, or `omitted` for something optional that is absent.
    state: &'static str,
    detail: String,
}
impl Check {
    fn value(&self) -> Value {
        json!({"name":self.name,"state":self.state,"detail":self.detail})
    }
    fn of(name: &'static str, result: std::result::Result<String, String>) -> Self {
        match result {
            Ok(detail) => Self {
                name,
                state: "completed",
                detail,
            },
            Err(detail) => Self {
                name,
                state: "failed",
                detail,
            },
        }
    }
    fn program(name: &'static str, file: &str) -> Self {
        match found(file) {
            Some(path) => Self::of(name, Ok(path.display().to_string())),
            None => Self {
                name,
                state: "omitted",
                detail: file.into(),
            },
        }
    }
}
/// A program on the search path.
fn found(file: &str) -> Option<PathBuf> {
    let file = format!("{file}{}", std::env::consts::EXE_SUFFIX);
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|directory| directory.join(&file))
        .find(|path| path.is_file())
}
async fn inspect(server: &str, keyFile: &Path) -> Vec<Check> {
    let text = |error: Failure| format!("{}: {}", error.code, error.details);
    let mut checks = vec![Check::of(
        "version",
        std::env::current_exe()
            .map(|path| format!("{}  {}", env!("CARGO_PKG_VERSION"), path.display()))
            .map_err(|error| error.to_string()),
    )];
    // The settings were read before this command ran.
    checks.push(Check::of(
        "settings",
        settingsPath()
            .map(|path| path.display().to_string())
            .map_err(text),
    ));
    checks.push(Check::of(
        "state",
        stateHome().map_err(text).and_then(|path| {
            std::fs::create_dir_all(&path)
                .and_then(|()| tempfile::NamedTempFile::new_in(&path))
                .map(|_| path.display().to_string())
                .map_err(|error| error.to_string())
        }),
    ));
    checks.push(Check::of(
        "server",
        connect(server, keyFile).await.map_err(text),
    ));
    for (name, file) in [("git", "git"), ("github", "gh")] {
        checks.push(Check::program(name, file));
    }
    checks
}
async fn connect(server: &str, keyFile: &Path) -> Result<String> {
    let client = ClientPort::remote(server, keyFile).await?;
    let found = async {
        let meta = client.discover().await?;
        let principal = super::principalOf(&client).await?;
        Ok(format!("{server}  {}  {principal}", meta.serverInstanceId))
    }
    .await;
    client.shutdown().await;
    found
}
fn report(locale: &Locale, checks: &[Check]) -> Text {
    let mut text = Text::default();
    for check in checks {
        let label = locale.t(match check.name {
            "version" => M::ClientVersion,
            "settings" => M::ClientSettings,
            "state" => M::ClientState,
            "server" => M::Server,
            "git" => M::ClientGit,
            _ => M::ClientGithub,
        });
        let mut row = crate::present::state(locale, check.state);
        row.push(plain(format!("  {label}  ")));
        row.push(dim(&check.detail));
        text.row(row);
    }
    text
}
