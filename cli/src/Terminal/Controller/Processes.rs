//! `/ps` and `/stop`: the background processes the model started with Exec
//! on this device. The device keeps them in `processes.json` in the client's
//! state directory and stops those named in `processes-stop.json` there.
use super::*;
use crate::Present::{Dim, Plain, Role, Span, Table, Text};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const ProcessFile: &str = "processes.json";
const StopFile: &str = "processes-stop.json";

/// One background process, as the device records it.
#[derive(Deserialize)]
struct Process {
    Id: String,
    /// The folder it runs in, as an absolute path.
    Folder: String,
    Command: String,
    Pid: u64,
    StartedAt: String,
    Running: bool,
    ExitCode: Option<i64>,
}
#[derive(Deserialize)]
struct ProcessTable {
    #[serde(default)]
    Processes: Vec<Process>,
}
/// The processes to stop, as the device reads them.
#[derive(Default, Deserialize, Serialize)]
struct StopRequest {
    #[serde(default)]
    Stop: Vec<String>,
}

fn StatePath(Name: &str) -> Result<PathBuf> {
    Ok(crate::App::State::StateHome()?.join(Name))
}
fn Fault(Error: impl ToString) -> Failure {
    Failure::New("Processes.Invalid", Error.to_string())
}
/// Reads a file of the state directory; an absent one gives nothing.
fn ReadState(Name: &str) -> Result<Option<Vec<u8>>> {
    match std::fs::read(StatePath(Name)?) {
        Ok(Bytes) => Ok(Some(Bytes)),
        Err(Error) if Error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(Error) => Err(Fault(Error)),
    }
}

impl App {
    /// `/ps` and `/stop [ID]`, when `text` is one of them.
    pub(super) fn ProcessTextCommand(&mut self, Text: &str) -> Result<bool> {
        let (Head, Rest) = crate::Present::FirstWord(Text);
        let Words: Vec<_> = Rest.split_whitespace().collect();
        match (Head.to_lowercase().as_str(), Words.as_slice()) {
            ("/ps", []) => self.ShowProcesses()?,
            ("/stop", Ids) => self.StopProcesses(Ids)?,
            _ => return Ok(false),
        }
        self.ConsumeCommand(Text)?;
        Ok(true)
    }
    /// The processes of the folder the interface was started in, or all of
    /// them when it was started in none.
    fn Processes(&self) -> Result<Vec<Process>> {
        let Table: ProcessTable = match ReadState(ProcessFile)? {
            Some(Bytes) => serde_json::from_slice(&Bytes).map_err(Fault)?,
            None => return Ok(Vec::new()),
        };
        let Folder = self.Folder.as_ref().map(|Folder| Folder.Path.as_str());
        Ok(Table
            .Processes
            .into_iter()
            .filter(|Process| Folder.is_none_or(|Folder| Process.Folder == Folder))
            .collect())
    }
    fn ShowProcesses(&mut self) -> Result<()> {
        let Processes = self.Processes()?;
        let Locale = &self.Locale;
        let mut Shown = Text::default();
        if Processes.is_empty() {
            Shown.Row(vec![Dim(Locale.T(M::ProcessesEmpty))]);
        } else {
            let mut Header = vec![
                Locale.T(M::ProcessId),
                "PID".to_owned(),
                Locale.T(M::ProcessState),
                Locale.T(M::ProcessStarted),
                Locale.T(M::ProcessCommand),
            ];
            let AllFolders = self.Folder.is_none();
            if AllFolders {
                Header.push(Locale.T(M::ProcessFolder));
            }
            let mut Listed = Table::New(Header).Flexible(4);
            for Process in &Processes {
                let State = if Process.Running {
                    Span(Locale.T(M::ProcessRunning), Role::Good)
                } else {
                    let Code = Process
                        .ExitCode
                        .map_or_else(|| "?".to_owned(), |Code| Code.to_string());
                    let Role = if Process.ExitCode == Some(0) {
                        Role::Dim
                    } else {
                        Role::Bad
                    };
                    Span(Locale.T(M::ProcessExited { Code: &Code }), Role)
                };
                let Started = match crate::FormatDate(&Process.StartedAt) {
                    Ok(Explicit) => Explicit,
                    // A time the device wrote in another form is shown as written.
                    Err(_) => Process.StartedAt.clone(),
                };
                let mut Cells = vec![
                    vec![Span(&Process.Id, Role::Accent)],
                    vec![Plain(Process.Pid.to_string())],
                    vec![State],
                    vec![Dim(Started)],
                    vec![Plain(&Process.Command)],
                ];
                if AllFolders {
                    Cells.push(vec![Dim(&Process.Folder)]);
                }
                Listed.Push(Cells);
            }
            Shown.Rows(Listed.Rows(None));
        }
        self.OpenPage(self.Locale.T(M::ProcessesTitle), Shown, None);
        Ok(())
    }
    /// Asks the device to stop the processes named, or every running process
    /// of the folder when none is named.
    fn StopProcesses(&mut self, Ids: &[&str]) -> Result<()> {
        let Processes = self.Processes()?;
        let Chosen: Vec<String> = if Ids.is_empty() {
            Processes
                .iter()
                .filter(|Process| Process.Running)
                .map(|Process| Process.Id.clone())
                .collect()
        } else {
            let mut Chosen = Vec::new();
            for Id in Ids {
                if !Processes.iter().any(|Process| Process.Id == *Id) {
                    return Err(Failure::New(
                        "Processes.Unknown",
                        self.Locale.T(M::ProcessUnknown { Id }),
                    ));
                }
                Chosen.push((*Id).to_owned());
            }
            Chosen
        };
        if Chosen.is_empty() {
            self.Notice = self.Locale.T(M::ProcessesNoneRunning);
            return Ok(());
        }
        let mut Request: StopRequest = match ReadState(StopFile)? {
            Some(Bytes) => match serde_json::from_slice(&Bytes) {
                Ok(Explicit) => Explicit,
                // A request the device left unreadable is replaced.
                Err(_) => StopRequest::default(),
            },
            None => StopRequest::default(),
        };
        for Id in &Chosen {
            if !Request.Stop.contains(Id) {
                Request.Stop.push(Id.clone());
            }
        }
        let Bytes = serde_json::to_vec(&Request).map_err(Fault)?;
        crate::Durable::ReplaceFile(&StatePath(StopFile)?, &Bytes).map_err(Fault)?;
        self.Notice = self.Locale.T(M::ProcessesStopRequested {
            Count: Chosen.len() as u64,
        });
        Ok(())
    }
}
