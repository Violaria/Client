use super::*;
#[cfg(unix)]
use std::{path::Path, time::Duration};

fn Environment<'a>(Rows: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
    move |Name| {
        Rows.iter()
            .find(|Row| Row.0 == Name)
            .map(|Row| Row.1.to_owned())
    }
}
fn Report(State: State, Message: Option<&str>, Session: Option<&str>) -> Report {
    Report {
        State,
        Message: Message.map(str::to_owned),
        Session: Session.map(str::to_owned),
    }
}
/// A command standing in for herdr: it appends its arguments to `record`, one command a line.
#[cfg(unix)]
fn Recorder(Directory: &Path, Exit: i32) -> (std::path::PathBuf, std::path::PathBuf) {
    let Record = Directory.join("record");
    let Binary = Directory.join("herdr");
    let Script = format!(
        "#!/bin/sh\nprintf '%s|' \"$@\" >> '{}'\necho >> '{}'\nexit {Exit}\n",
        Record.display(),
        Record.display()
    );
    std::fs::write(&Binary, Script).unwrap();
    std::fs::set_permissions(&Binary, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    (Binary, Record)
}
#[cfg(unix)]
fn InPane(Binary: &Path) -> Reporter {
    let Binary = Binary.display().to_string();
    let Rows = [
        ("HERDR_ENV", "1"),
        ("HERDR_PANE_ID", "p_7"),
        ("HERDR_BIN_PATH", Binary.as_str()),
    ];
    Reporter::Within(Environment(&Rows), vec![]).unwrap()
}
/// Waits for the command in flight and returns what it ended with.
#[cfg(unix)]
fn Settled(Reporter: &mut Reporter) -> Result<bool> {
    for _ in 0..500 {
        match Reporter.Busy() {
            Ok(true) => std::thread::sleep(Duration::from_millis(10)),
            Other => return Other,
        }
    }
    panic!("The command did not end");
}
#[cfg(unix)]
fn Recorded(Record: &Path) -> Vec<Vec<String>> {
    std::fs::read_to_string(Record)
        .unwrap()
        .lines()
        .map(|Line| Line.split_terminator('|').map(str::to_owned).collect())
        .collect()
}
#[test]
fn TheReporterExistsOnlyInAHerdrPane() {
    let Pane = [
        ("HERDR_ENV", "1"),
        ("HERDR_PANE_ID", "p_7"),
        ("HERDR_BIN_PATH", "/opt/herdr"),
    ];
    assert!(Reporter::Within(Environment(&Pane), vec![]).is_some());
    assert!(Reporter::Within(Environment(&[]), vec![]).is_none());
    assert!(Reporter::Within(Environment(&Pane[1..]), vec![]).is_none());
    assert!(Reporter::Within(Environment(&Pane[..2]), vec![]).is_none());
    let Outside = [("HERDR_ENV", "0"), Pane[1], Pane[2]];
    assert!(Reporter::Within(Environment(&Outside), vec![]).is_none());
    let Unnamed = [Pane[0], ("HERDR_PANE_ID", ""), Pane[2]];
    assert!(Reporter::Within(Environment(&Unnamed), vec![]).is_none());
}
#[test]
fn AReportNamesTheStateTheSessionAndTheCommandThatReopensTheInterface() {
    let Options = vec!["--server".to_owned(), "https://host.example".to_owned()];
    let Blocked = Report(State::Blocked, Some("Approval · s1 · exec"), Some("s1"));
    assert_eq!(
        ReportArguments("p_7", 42, &Blocked, &Options),
        [
            "pane",
            "report-agent",
            "p_7",
            "--source",
            "armillary",
            "--agent",
            "armillary",
            "--state",
            "blocked",
            "--seq",
            "42",
            "--message",
            "Approval · s1 · exec",
            "--agent-session-id",
            "s1",
            "--",
            "armillary",
            "--server",
            "https://host.example",
            "Session",
            "Open",
            "s1"
        ]
    );
    // The lobby reopens as the lobby.
    let Idle = Report(State::Idle, None, None);
    assert_eq!(
        ReportArguments("p_7", 43, &Idle, &[])[7..],
        ["--state", "idle", "--seq", "43", "--", "armillary"]
    );
    // herdr refuses an apostrophe or a control character; such a command is left out.
    for Refused in ["/home/o'neil/host.json", "a\nb"] {
        let Options = vec!["--key-file".to_owned(), Refused.to_owned()];
        let Arguments = ReportArguments("p_7", 44, &Idle, &Options);
        assert_eq!(Arguments[7..], ["--state", "idle", "--seq", "44"]);
    }
    assert_eq!(
        ReleaseArguments("p_7", 45),
        [
            "pane",
            "release-agent",
            "p_7",
            "--source",
            "armillary",
            "--agent",
            "armillary",
            "--seq",
            "45"
        ]
    );
}
#[cfg(unix)]
#[test]
fn OnlyAChangedStateIsToldWithARisingSequenceAndQuittingReleasesThePane() {
    let Directory = tempfile::tempdir().unwrap();
    let (Binary, Record) = Recorder(Directory.path(), 0);
    let mut Reporter = InPane(&Binary);
    // Nothing was told yet, so there is nothing to release.
    Reporter.Release().unwrap();
    assert!(!Record.exists());
    let Idle = Report(State::Idle, None, None);
    let Working = Report(State::Working, None, Some("s1"));
    Reporter.Report(&Idle).unwrap();
    assert!(!Settled(&mut Reporter).unwrap());
    Reporter.Report(&Idle).unwrap();
    assert!(!Settled(&mut Reporter).unwrap());
    Reporter.Report(&Working).unwrap();
    assert!(!Settled(&mut Reporter).unwrap());
    Reporter.Release().unwrap();
    assert!(!Settled(&mut Reporter).unwrap());
    let Commands = Recorded(&Record);
    let States: Vec<_> = Commands.iter().map(|Command| Command[1].as_str()).collect();
    assert_eq!(States, ["report-agent", "report-agent", "release-agent"]);
    assert_eq!(Commands[0][7..9], ["--state", "idle"]);
    assert_eq!(Commands[1][7..9], ["--state", "working"]);
    let Sequence = |Command: &Vec<String>| -> u64 {
        let At = Command.iter().position(|Word| Word == "--seq").unwrap();
        Command[At + 1].parse().unwrap()
    };
    assert!(Sequence(&Commands[0]) < Sequence(&Commands[1]));
    assert!(Sequence(&Commands[1]) < Sequence(&Commands[2]));
}
#[cfg(unix)]
#[test]
fn AFailedReportIsAFaultOnceAndNoFurtherCommandIsRun() {
    let Directory = tempfile::tempdir().unwrap();
    let (Binary, Record) = Recorder(Directory.path(), 3);
    let mut Reporter = InPane(&Binary);
    let Idle = Report(State::Idle, None, None);
    let Working = Report(State::Working, None, None);
    Reporter.Report(&Idle).unwrap();
    // The failure is seen when the command has ended, at the next report.
    while Reporter
        .Flying
        .as_mut()
        .unwrap()
        .try_wait()
        .unwrap()
        .is_none()
    {
        std::thread::sleep(Duration::from_millis(10));
    }
    let Fault = Reporter.Report(&Working).unwrap_err();
    assert_eq!(Fault.Code, "Terminal.Herdr");
    Reporter.Report(&Working).unwrap();
    Reporter.Release().unwrap();
    assert_eq!(Recorded(&Record).len(), 1);
    // A herdr binary that cannot be started is the same fault.
    let mut Missing = InPane(&Directory.path().join("absent"));
    assert_eq!(Missing.Report(&Idle).unwrap_err().Code, "Terminal.Herdr");
    Missing.Report(&Working).unwrap();
}
