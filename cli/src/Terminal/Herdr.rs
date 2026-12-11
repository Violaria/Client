//! Reports the state of the interactive terminal to herdr, the terminal
//! workspace manager, when the terminal runs in one of its panes. herdr then
//! lists the pane as an agent, notifies the person of a block, and reopens
//! the interface after its server restarts. The reports are herdr's
//! documented ones ("Add Herdr support to your agent"), made by running the
//! herdr binary that owns the pane.
use super::Controller::App;
use crate::{
    Transport::{Failure, Result},
    Workbench::Model::NeedsPerson,
};
use std::{
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

/// The name herdr shows for the pane, and the source of these reports.
const Agent: &str = "armillary";
/// The command that starts the client, as herdr runs it to reopen the interface.
const Program: &str = "armillary";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Idle,
    Working,
    Blocked,
}
impl State {
    fn Name(self) -> &'static str {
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
    pub State: State,
    pub Message: Option<String>,
    pub Session: Option<String>,
}
/// The state of the interface as herdr's three states: blocked while the
/// attention list holds an item that needs the person, working while the
/// selected Session has an active Run, idle otherwise.
pub(super) fn Standing(App: &App) -> Report {
    let Asking = App
        .Attention
        .iter()
        .find(|Item| NeedsPerson(&Item.Kind))
        .map(|Item| super::Panes::ItemText(Item, &App.Locale));
    let State = match (&Asking, App.ActiveRun()) {
        (Some(_), _) => State::Blocked,
        (None, Some(_)) => State::Working,
        (None, None) => State::Idle,
    };
    Report {
        State,
        Message: Asking,
        Session: App.Session.clone(),
    }
}
/// The command that reopens the interface: the client, the options it was
/// started with, and the Session it shows.
fn Resume(Options: &[String], Session: Option<&str>) -> Option<Vec<String>> {
    let mut Command = vec![Program.to_owned()];
    Command.extend(Options.iter().cloned());
    if let Some(Session) = Session {
        Command.extend(["Session".into(), "Open".into(), Session.into()]);
    }
    // herdr refuses a command with an apostrophe or a control character in an argument.
    let Accepted = |Argument: &String| {
        !Argument
            .chars()
            .any(|Character| Character == '\'' || Character.is_control())
    };
    Command.iter().all(Accepted).then_some(Command)
}
/// The arguments of the herdr command that makes a report.
fn ReportArguments(Pane: &str, Sequence: u64, Report: &Report, Options: &[String]) -> Vec<String> {
    let mut Arguments: Vec<String> = ["pane", "report-agent", Pane]
        .into_iter()
        .chain(["--source", Agent, "--agent", Agent])
        .chain(["--state", Report.State.Name()])
        .map(String::from)
        .collect();
    Arguments.extend(["--seq".into(), Sequence.to_string()]);
    if let Some(Message) = &Report.Message {
        Arguments.extend(["--message".into(), Message.clone()]);
    }
    if let Some(Session) = &Report.Session {
        Arguments.extend(["--agent-session-id".into(), Session.clone()]);
    }
    if let Some(Command) = Resume(Options, Report.Session.as_deref()) {
        Arguments.push("--".into());
        Arguments.extend(Command);
    }
    Arguments
}
/// The arguments of the herdr command that releases the pane.
fn ReleaseArguments(Pane: &str, Sequence: u64) -> Vec<String> {
    ["pane", "release-agent", Pane]
        .into_iter()
        .chain(["--source", Agent, "--agent", Agent, "--seq"])
        .map(String::from)
        .chain([Sequence.to_string()])
        .collect()
}
fn Fault(Details: impl ToString) -> Failure {
    Failure::New("Terminal.Herdr", Details.to_string())
}

pub struct Reporter {
    Binary: PathBuf,
    Pane: String,
    /// The options the client was started with, which the resume command repeats.
    Options: Vec<String>,
    /// The last report handed to herdr.
    Sent: Option<Report>,
    Sequence: u64,
    /// The herdr command that is still running.
    Flying: Option<Child>,
    /// A report failed; no further one is made in this run.
    Stopped: bool,
}
impl Reporter {
    /// The reporter of a herdr pane, as herdr's environment names it; none
    /// outside herdr.
    pub fn Within(Variable: impl Fn(&str) -> Option<String>, Options: Vec<String>) -> Option<Self> {
        let Set = |Name: &str| Variable(Name).filter(|Value| !Value.is_empty());
        if Set("HERDR_ENV")? != "1" {
            return None;
        }
        Some(Self {
            Binary: Set("HERDR_BIN_PATH")?.into(),
            Pane: Set("HERDR_PANE_ID")?,
            Options,
            Sent: None,
            Sequence: 0,
            Flying: None,
            Stopped: false,
        })
    }
    /// A sequence number above every earlier one of this source: the time,
    /// raised where the clock has not moved.
    fn Next(&mut self) -> Result<u64> {
        let Now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(Fault)?;
        let Now = u64::try_from(Now.as_nanos()).map_err(Fault)?;
        self.Sequence = Now.max(self.Sequence + 1);
        Ok(self.Sequence)
    }
    fn Start(&mut self, Arguments: Vec<String>) -> Result<()> {
        let Child = Command::new(&self.Binary)
            .args(Arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(Fault)?;
        self.Flying = Some(Child);
        Ok(())
    }
    /// Whether the last herdr command is still running; its failure is a fault.
    fn Busy(&mut self) -> Result<bool> {
        let Some(Child) = &mut self.Flying else {
            return Ok(false);
        };
        match Child.try_wait().map_err(Fault)? {
            None => Ok(true),
            Some(Status) => {
                self.Flying = None;
                if Status.success() {
                    Ok(false)
                } else {
                    Err(Fault(format!("herdr: {Status}")))
                }
            }
        }
    }
    /// Tells herdr the state where it differs from the last one told. While a
    /// report is in flight the call returns, so only the latest state follows.
    pub fn Report(&mut self, Report: &Report) -> Result<()> {
        if self.Stopped {
            return Ok(());
        }
        let Told = self.Tell(Report);
        self.Stopped = Told.is_err();
        Told
    }
    fn Tell(&mut self, Report: &Report) -> Result<()> {
        if self.Busy()? || self.Sent.as_ref() == Some(Report) {
            return Ok(());
        }
        let Sequence = self.Next()?;
        self.Start(ReportArguments(&self.Pane, Sequence, Report, &self.Options))?;
        self.Sent = Some(Report.clone());
        Ok(())
    }
    /// Releases the pane as the person quits. The command outlives the client.
    pub fn Release(&mut self) -> Result<()> {
        if self.Stopped || self.Sent.is_none() {
            return Ok(());
        }
        let Sequence = self.Next()?;
        self.Start(ReleaseArguments(&self.Pane, Sequence))
    }
}
#[cfg(test)]
#[path = "HerdrTests.rs"]
mod Tests;
