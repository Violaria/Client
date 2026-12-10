use super::*;
#[cfg(unix)]
use std::{path::Path, time::Duration};

fn environment<'a>(rows: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
    move |name| {
        rows.iter()
            .find(|row| row.0 == name)
            .map(|row| row.1.to_owned())
    }
}
fn report(state: State, message: Option<&str>, session: Option<&str>) -> Report {
    Report {
        state,
        message: message.map(str::to_owned),
        session: session.map(str::to_owned),
    }
}
/// A command standing in for herdr: it appends its arguments to `record`, one command a line.
#[cfg(unix)]
fn recorder(directory: &Path, exit: i32) -> (std::path::PathBuf, std::path::PathBuf) {
    let record = directory.join("record");
    let binary = directory.join("herdr");
    let script = format!(
        "#!/bin/sh\nprintf '%s|' \"$@\" >> '{}'\necho >> '{}'\nexit {exit}\n",
        record.display(),
        record.display()
    );
    std::fs::write(&binary, script).unwrap();
    std::fs::set_permissions(&binary, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    (binary, record)
}
#[cfg(unix)]
fn inPane(binary: &Path) -> Reporter {
    let binary = binary.display().to_string();
    let rows = [
        ("HERDR_ENV", "1"),
        ("HERDR_PANE_ID", "p_7"),
        ("HERDR_BIN_PATH", binary.as_str()),
    ];
    Reporter::within(environment(&rows), vec![]).unwrap()
}
/// Waits for the command in flight and returns what it ended with.
#[cfg(unix)]
fn settled(reporter: &mut Reporter) -> Result<bool> {
    for _ in 0..500 {
        match reporter.busy() {
            Ok(true) => std::thread::sleep(Duration::from_millis(10)),
            other => return other,
        }
    }
    panic!("The command did not end");
}
#[cfg(unix)]
fn recorded(record: &Path) -> Vec<Vec<String>> {
    std::fs::read_to_string(record)
        .unwrap()
        .lines()
        .map(|line| line.split_terminator('|').map(str::to_owned).collect())
        .collect()
}
#[test]
fn theReporterExistsOnlyInAHerdrPane() {
    let pane = [
        ("HERDR_ENV", "1"),
        ("HERDR_PANE_ID", "p_7"),
        ("HERDR_BIN_PATH", "/opt/herdr"),
    ];
    assert!(Reporter::within(environment(&pane), vec![]).is_some());
    assert!(Reporter::within(environment(&[]), vec![]).is_none());
    assert!(Reporter::within(environment(&pane[1..]), vec![]).is_none());
    assert!(Reporter::within(environment(&pane[..2]), vec![]).is_none());
    let outside = [("HERDR_ENV", "0"), pane[1], pane[2]];
    assert!(Reporter::within(environment(&outside), vec![]).is_none());
    let unnamed = [pane[0], ("HERDR_PANE_ID", ""), pane[2]];
    assert!(Reporter::within(environment(&unnamed), vec![]).is_none());
}
#[test]
fn aReportNamesTheStateTheSessionAndTheCommandThatReopensTheInterface() {
    let options = vec!["--server".to_owned(), "https://host.example".to_owned()];
    let blocked = report(State::Blocked, Some("Approval · s1 · exec"), Some("s1"));
    assert_eq!(
        reportArguments("p_7", 42, &blocked, &options),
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
            "session",
            "open",
            "s1"
        ]
    );
    // The lobby reopens as the lobby.
    let idle = report(State::Idle, None, None);
    assert_eq!(
        reportArguments("p_7", 43, &idle, &[])[7..],
        ["--state", "idle", "--seq", "43", "--", "armillary"]
    );
    // herdr refuses an apostrophe or a control character; such a command is left out.
    for refused in ["/home/o'neil/host.json", "a\nb"] {
        let options = vec!["--local".to_owned(), refused.to_owned()];
        let arguments = reportArguments("p_7", 44, &idle, &options);
        assert_eq!(arguments[7..], ["--state", "idle", "--seq", "44"]);
    }
    assert_eq!(
        releaseArguments("p_7", 45),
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
fn onlyAChangedStateIsToldWithARisingSequenceAndQuittingReleasesThePane() {
    let directory = tempfile::tempdir().unwrap();
    let (binary, record) = recorder(directory.path(), 0);
    let mut reporter = inPane(&binary);
    // Nothing was told yet, so there is nothing to release.
    reporter.release().unwrap();
    assert!(!record.exists());
    let idle = report(State::Idle, None, None);
    let working = report(State::Working, None, Some("s1"));
    reporter.report(&idle).unwrap();
    assert!(!settled(&mut reporter).unwrap());
    reporter.report(&idle).unwrap();
    assert!(!settled(&mut reporter).unwrap());
    reporter.report(&working).unwrap();
    assert!(!settled(&mut reporter).unwrap());
    reporter.release().unwrap();
    assert!(!settled(&mut reporter).unwrap());
    let commands = recorded(&record);
    let states: Vec<_> = commands.iter().map(|command| command[1].as_str()).collect();
    assert_eq!(states, ["report-agent", "report-agent", "release-agent"]);
    assert_eq!(commands[0][7..9], ["--state", "idle"]);
    assert_eq!(commands[1][7..9], ["--state", "working"]);
    let sequence = |command: &Vec<String>| -> u64 {
        let at = command.iter().position(|word| word == "--seq").unwrap();
        command[at + 1].parse().unwrap()
    };
    assert!(sequence(&commands[0]) < sequence(&commands[1]));
    assert!(sequence(&commands[1]) < sequence(&commands[2]));
}
#[cfg(unix)]
#[test]
fn aFailedReportIsAFaultOnceAndNoFurtherCommandIsRun() {
    let directory = tempfile::tempdir().unwrap();
    let (binary, record) = recorder(directory.path(), 3);
    let mut reporter = inPane(&binary);
    let idle = report(State::Idle, None, None);
    let working = report(State::Working, None, None);
    reporter.report(&idle).unwrap();
    // The failure is seen when the command has ended, at the next report.
    while reporter
        .flying
        .as_mut()
        .unwrap()
        .try_wait()
        .unwrap()
        .is_none()
    {
        std::thread::sleep(Duration::from_millis(10));
    }
    let fault = reporter.report(&working).unwrap_err();
    assert_eq!(fault.code, "terminal.herdr");
    reporter.report(&working).unwrap();
    reporter.release().unwrap();
    assert_eq!(recorded(&record).len(), 1);
    // A herdr binary that cannot be started is the same fault.
    let mut missing = inPane(&directory.path().join("absent"));
    assert_eq!(missing.report(&idle).unwrap_err().code, "terminal.herdr");
    missing.report(&working).unwrap();
}
