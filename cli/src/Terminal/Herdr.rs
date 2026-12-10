//! Reports the state of the interactive terminal to herdr, the terminal
//! workspace manager, when the terminal runs in one of its panes. herdr then
//! lists the pane as an agent, notifies the person of a block, and reopens
//! the interface after its server restarts. The reports are herdr's
//! documented ones ("Add Herdr support to your agent"), made by running the
//! herdr binary that owns the pane.
use super::Controller::App;
use crate::{
    Transport::{Failure, Result},
    Workbench::Model::needsPerson,
};
use std::{
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

/// The name herdr shows for the pane, and the source of these reports.
const AGENT: &str = "armillary";
/// The command that starts the client, as herdr runs it to reopen the interface.
const PROGRAM: &str = "armillary";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Idle,
    Working,
    Blocked,
}
impl State {
    fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Working => "working",
            Self::Blocked => "blocked",
        }
    }
}
/// What herdr is told: the state, what the person is needed for, and the
/// Session the interface shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub state: State,
    pub message: Option<String>,
    pub session: Option<String>,
}
/// The state of the interface as herdr's three states: blocked while the
/// attention list holds an item that needs the person, working while the
/// selected Session has an active Run, idle otherwise.
pub(super) fn standing(app: &App) -> Report {
    let asking = app
        .attention
        .iter()
        .find(|item| needsPerson(&item.kind))
        .map(|item| super::Panes::itemText(item, &app.locale));
    let state = match (&asking, app.activeRun()) {
        (Some(_), _) => State::Blocked,
        (None, Some(_)) => State::Working,
        (None, None) => State::Idle,
    };
    Report {
        state,
        message: asking,
        session: app.session.clone(),
    }
}
/// The command that reopens the interface: the client, the options it was
/// started with, and the Session it shows.
fn resume(options: &[String], session: Option<&str>) -> Option<Vec<String>> {
    let mut command = vec![PROGRAM.to_owned()];
    command.extend(options.iter().cloned());
    if let Some(session) = session {
        command.extend(["session".into(), "open".into(), session.into()]);
    }
    // herdr refuses a command with an apostrophe or a control character in an argument.
    let accepted = |argument: &String| {
        !argument
            .chars()
            .any(|character| character == '\'' || character.is_control())
    };
    command.iter().all(accepted).then_some(command)
}
/// The arguments of the herdr command that makes a report.
fn reportArguments(pane: &str, sequence: u64, report: &Report, options: &[String]) -> Vec<String> {
    let mut arguments: Vec<String> = ["pane", "report-agent", pane]
        .into_iter()
        .chain(["--source", AGENT, "--agent", AGENT])
        .chain(["--state", report.state.name()])
        .map(String::from)
        .collect();
    arguments.extend(["--seq".into(), sequence.to_string()]);
    if let Some(message) = &report.message {
        arguments.extend(["--message".into(), message.clone()]);
    }
    if let Some(session) = &report.session {
        arguments.extend(["--agent-session-id".into(), session.clone()]);
    }
    if let Some(command) = resume(options, report.session.as_deref()) {
        arguments.push("--".into());
        arguments.extend(command);
    }
    arguments
}
/// The arguments of the herdr command that releases the pane.
fn releaseArguments(pane: &str, sequence: u64) -> Vec<String> {
    ["pane", "release-agent", pane]
        .into_iter()
        .chain(["--source", AGENT, "--agent", AGENT, "--seq"])
        .map(String::from)
        .chain([sequence.to_string()])
        .collect()
}
fn fault(details: impl ToString) -> Failure {
    Failure::new("terminal.herdr", details.to_string())
}

pub struct Reporter {
    binary: PathBuf,
    pane: String,
    /// The options the client was started with, which the resume command repeats.
    options: Vec<String>,
    /// The last report handed to herdr.
    sent: Option<Report>,
    sequence: u64,
    /// The herdr command that is still running.
    flying: Option<Child>,
    /// A report failed; no further one is made in this run.
    stopped: bool,
}
impl Reporter {
    /// The reporter of a herdr pane, as herdr's environment names it; none
    /// outside herdr.
    pub fn within(variable: impl Fn(&str) -> Option<String>, options: Vec<String>) -> Option<Self> {
        let set = |name: &str| variable(name).filter(|value| !value.is_empty());
        if set("HERDR_ENV")? != "1" {
            return None;
        }
        Some(Self {
            binary: set("HERDR_BIN_PATH")?.into(),
            pane: set("HERDR_PANE_ID")?,
            options,
            sent: None,
            sequence: 0,
            flying: None,
            stopped: false,
        })
    }
    /// A sequence number above every earlier one of this source: the time,
    /// raised where the clock has not moved.
    fn next(&mut self) -> Result<u64> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(fault)?;
        let now = u64::try_from(now.as_nanos()).map_err(fault)?;
        self.sequence = now.max(self.sequence + 1);
        Ok(self.sequence)
    }
    fn start(&mut self, arguments: Vec<String>) -> Result<()> {
        let child = Command::new(&self.binary)
            .args(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(fault)?;
        self.flying = Some(child);
        Ok(())
    }
    /// Whether the last herdr command is still running; its failure is a fault.
    fn busy(&mut self) -> Result<bool> {
        let Some(child) = &mut self.flying else {
            return Ok(false);
        };
        match child.try_wait().map_err(fault)? {
            None => Ok(true),
            Some(status) => {
                self.flying = None;
                if status.success() {
                    Ok(false)
                } else {
                    Err(fault(format!("herdr: {status}")))
                }
            }
        }
    }
    /// Tells herdr the state where it differs from the last one told. While a
    /// report is in flight the call returns, so only the latest state follows.
    pub fn report(&mut self, report: &Report) -> Result<()> {
        if self.stopped {
            return Ok(());
        }
        let told = self.tell(report);
        self.stopped = told.is_err();
        told
    }
    fn tell(&mut self, report: &Report) -> Result<()> {
        if self.busy()? || self.sent.as_ref() == Some(report) {
            return Ok(());
        }
        let sequence = self.next()?;
        self.start(reportArguments(&self.pane, sequence, report, &self.options))?;
        self.sent = Some(report.clone());
        Ok(())
    }
    /// Releases the pane as the person quits. The command outlives the client.
    pub fn release(&mut self) -> Result<()> {
        if self.stopped || self.sent.is_none() {
            return Ok(());
        }
        let sequence = self.next()?;
        self.start(releaseArguments(&self.pane, sequence))
    }
}
#[cfg(test)]
#[path = "HerdrTests.rs"]
mod Tests;
