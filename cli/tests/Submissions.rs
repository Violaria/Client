#[path = "Support/TestExecutable.rs"]
mod TestExecutable;
use ArmillaryCli::App::Submission::Submission;
use ArmillaryProtocol::RunRequest;
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
    time::Duration,
};

/// The identity a fixture server reports for the key it is sent.
fn Identity() -> serde_json::Value {
    let Access = serde_json::json!({"Scopes":[],"Grants":{"Models":{"Kind":"All"},"Recipes":{"Kind":"All"},"Workspaces":{"Kind":"All"}}});
    serde_json::json!({"Principal":{"Id":"owner","Name":"Owner","Status":"Active","Access":Access,"CreatedAt":"2026-11-13T00:00:00Z"},"Credential":{"Kind":"Key","KeyId":"fixturekey0001"},"Access":Access})
}
#[test]
fn ControlValuesSurviveExplicitRetryAndDurableIntent() {
    let Snapshot = json!({"Runs":[{"Id":"Run","Controls":{"topK":23,"thinking":false}}]});
    let Request = ArmillaryCli::App::Submission::RunRequest(
        "Retry".into(),
        Some("Run".into()),
        Some(&Snapshot),
    )
    .unwrap();
    assert_eq!(json!(Request.Controls), Snapshot["Runs"][0]["Controls"]);
    let Dir = tempfile::tempdir().unwrap();
    let State = Submission::Open(Dir.path(), "Host", "Session").unwrap();
    let Original = State.Prepare(Request.clone(), None).unwrap();
    let mut Changed = Request;
    Changed.Controls = None;
    assert_eq!(
        State.Prepare(Changed, None).unwrap_err().Code,
        "Submission.Pending"
    );
    drop(State);
    let Restored = Submission::Open(Dir.path(), "Host", "Session").unwrap();
    assert_eq!(
        Restored.Pending().unwrap().unwrap().Request,
        Original.Request
    );
}

#[test]
fn WorkflowRetryPreservesSelectorAndOriginalInput() {
    let Snapshot = json!({"Runs":[{"Id":"Run","State":"Interrupted","Workflow":{"Workflow":"audit","Input":{"Source":"original"}}}]});
    let Request = ArmillaryCli::App::Submission::RunRequest(
        "retry note".into(),
        Some("Run".into()),
        Some(&Snapshot),
    )
    .unwrap();
    assert_eq!(json!(Request.Workflow), Snapshot["Runs"][0]["Workflow"]);
    let Temp = tempfile::tempdir().unwrap();
    let State = Submission::Open(Temp.path(), "Host", "Session").unwrap();
    State.Prepare(Request.clone(), None).unwrap();
    let mut Changed = Request;
    Changed.Workflow = None;
    assert_eq!(
        State.Prepare(Changed, None).unwrap_err().Code,
        "Submission.Pending"
    );
}

#[test]
fn DurableIntentIsPrivateExclusiveAndCannotBeOverwritten() {
    let Temp = tempfile::tempdir().unwrap();
    let Store = Submission::Open(Temp.path(), "remote:host", "s").unwrap();
    assert_eq!(
        Submission::Open(Temp.path(), "remote:host", "s")
            .err()
            .unwrap()
            .Code,
        "Submission.Busy"
    );
    let Request = RunRequest {
        TimeZone: None,
        CompactionWindow: None,
        Controls: None,
        Compaction: None,
        Skill: None,
        Workflow: None,
        Input: "Original".into(),
        AttemptOf: None,
        Driven: None,
        Attachments: None,
    };
    let Saved = Store.Prepare(Request.clone(), None).unwrap();
    assert_eq!(
        Store
            .Prepare(Request.clone(), Some("Different".into()))
            .unwrap_err()
            .Code,
        "Submission.Pending"
    );
    drop(Store);
    let Restarted = Submission::Open(Temp.path(), "remote:host", "s").unwrap();
    assert_eq!(Restarted.Prepare(Request, None).unwrap().Key, Saved.Key);
    assert!(
        Submission::Open(Temp.path(), "local:host", "s")
            .unwrap()
            .Pending()
            .unwrap()
            .is_none()
    );
    let File = std::fs::read_dir(Temp.path())
        .unwrap()
        .map(|Entry| Entry.unwrap().path())
        .find(|Path| {
            Path.extension()
                .is_some_and(|Extension| Extension == "json")
        })
        .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&File).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    std::fs::write(File, b"Broken").unwrap();
    assert_eq!(Restarted.Pending().unwrap_err().Code, "Submission.Storage");
}

#[test]
fn NewCliProcessRetriesAcceptedRequestWithoutAnotherRun() {
    RequestRecovery("Run");
}
#[test]
fn NewCliProcessRetriesQueuedTextWithOriginalPriorityAndIdentity() {
    RequestRecovery("Input");
}
#[test]
fn NewCliProcessRetriesScheduleCreationWithoutDuplicate() {
    RequestRecovery("Cron");
}
#[test]
fn NewCliProcessRetriesAgentMessageWithOriginalTargetAndKey() {
    RequestRecovery("Agent");
}
#[test]
fn AcceptedAgentWithFailedOwnerLookupRetainsOriginalIntent() {
    RequestRecovery("agent-start");
}
#[derive(Clone, Copy)]
struct RecoveryKind {
    StartAgent: bool,
    Agent: bool,
    Queued: bool,
    Cron: bool,
}
struct RecoveryFixture {
    Kind: RecoveryKind,
    Temp: tempfile::TempDir,
    Token: std::path::PathBuf,
    Url: String,
    Path: std::path::PathBuf,
    Calls: Arc<Mutex<Vec<(String, Value)>>>,
    Stop: Arc<std::sync::atomic::AtomicBool>,
    Server: std::thread::JoinHandle<()>,
}
impl RecoveryFixture {
    fn Cli(&self, Args: &[&str]) -> std::process::Output {
        TestExecutable::Command()
            .args([
                "--server",
                &self.Url,
                "--keyFile",
                self.Token.to_str().unwrap(),
                "--json",
            ])
            .args(Args)
            .env("XDG_STATE_HOME", self.Temp.path().join("state"))
            .env("XDG_CONFIG_HOME", self.Temp.path().join("config"))
            .output()
            .unwrap()
    }
    fn CronArgs(&self) -> [&str; 5] {
        ["Cron", "Create", "s", "--file", self.Path.to_str().unwrap()]
    }
    fn StartArgs(&self) -> [&str; 5] {
        ["Agent", "Start", "s", "--file", self.Path.to_str().unwrap()]
    }
}
fn RequestRecovery(Kind: &str) {
    let StartAgent = Kind == "agent-start";
    let Kind = RecoveryKind {
        StartAgent,
        Agent: Kind == "Agent" || StartAgent,
        Queued: Kind == "Input",
        Cron: Kind == "Cron",
    };
    let Fixture = StartRecoveryFixture(Kind);
    SubmitWithLostResponse(&Fixture);
    InspectPendingRecord(&Fixture);
    RefuseChangedRequest(&Fixture);
    RetryWithOriginalKey(&Fixture);
    ConfirmPendingCleared(&Fixture);
    StopRecoveryFixture(Fixture);
}
fn StartRecoveryFixture(Kind: RecoveryKind) -> RecoveryFixture {
    let Temp = tempfile::tempdir().unwrap();
    let Token = Temp.path().join("token");
    ArmillaryCli::Durable::ReplaceFile(&Token, b"Fixture").unwrap();
    let Listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let Url = format!("http://{}", Listener.local_addr().unwrap());
    Listener.set_nonblocking(true).unwrap();
    let Calls = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
    let Seen = Calls.clone();
    let Stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let Stopped = Stop.clone();
    let Server = ServeRecoveryRequests(Kind, Listener, Seen, Stopped);
    let Path = Temp.path().join("request.json");
    RecoveryFixture {
        Kind,
        Temp,
        Token,
        Url,
        Path,
        Calls,
        Stop,
        Server,
    }
}
fn ServeRecoveryRequests(
    Kind: RecoveryKind,
    Listener: TcpListener,
    Seen: Arc<Mutex<Vec<(String, Value)>>>,
    Stopped: Arc<std::sync::atomic::AtomicBool>,
) -> std::thread::JoinHandle<()> {
    let RecoveryKind {
        StartAgent,
        Agent,
        Queued,
        Cron,
    } = Kind;
    std::thread::spawn(move || {
        while !Stopped.load(std::sync::atomic::Ordering::SeqCst) {
            let (mut Socket, _) = match Listener.accept() {
                Ok(Connection) => Connection,
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
            };
            // Winsock passes the listener's nonblocking mode to the accepted socket.
            Socket.set_nonblocking(false).unwrap();
            Socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut Bytes = Vec::new();
            let mut Buffer = [0; 4096];
            let End = loop {
                let Count = Socket.read(&mut Buffer).unwrap();
                if Count == 0 {
                    break None;
                }
                Bytes.extend_from_slice(&Buffer[..Count]);
                if let Some(HeaderEnd) = Bytes.windows(4).position(|Window| Window == b"\r\n\r\n") {
                    break Some(HeaderEnd + 4);
                }
            };
            let Some(End) = End else { continue };
            let Headers = String::from_utf8_lossy(&Bytes[..End]).into_owned();
            let Header = |Name: &str| {
                Headers.lines().skip(1).find_map(|Line| {
                    let (Key, Value) = Line.split_once(':')?;
                    Key.eq_ignore_ascii_case(Name).then(|| Value.trim())
                })
            };
            let Size = Header("Content-Length")
                .and_then(|Value| Value.parse::<usize>().ok())
                .unwrap_or(0);
            while Bytes.len() < End + Size {
                let Count = Socket.read(&mut Buffer).unwrap();
                assert!(Count > 0, "Truncated request body");
                Bytes.extend_from_slice(&Buffer[..Count]);
            }
            let Path = Headers
                .lines()
                .next()
                .unwrap()
                .split_whitespace()
                .nth(1)
                .unwrap();
            let Result = if Path == "/Api/V3/Auth" {
                Identity()
            } else if Path == "/Api/V3/Meta" {
                json!({"ServerInstanceId":"fixture-host","SupportedProtocols":["3.0"],"Features":["SessionAgents"],"Limits":{}})
            } else if Path.ends_with(if StartAgent {
                "/Agents"
            } else if Agent {
                "/Agents/a/Inbox"
            } else if Cron {
                "/Crons"
            } else if Queued {
                "/Inputs"
            } else {
                "/Runs"
            }) {
                let Key = Header("Idempotency-Key").unwrap().to_string();
                let Body: Value = serde_json::from_slice(&Bytes[End..End + Size]).unwrap();
                let mut Requests = Seen.lock().unwrap();
                Requests.push((Key, Body.clone()));
                if Requests.len() == 1 && !StartAgent {
                    continue;
                } // Accept once and lose the first response.
                if StartAgent {
                    use sha2::{Digest, Sha256};
                    let mut ReceiptBody = json!({"Operation":"Start","Request":Body});
                    ReceiptBody.sort_all_objects();
                    json!({"AgentId":"a","ExecutionId":"original-execution","RequestDigest":format!("{:x}",Sha256::digest(serde_json::to_vec(&ReceiptBody).unwrap()))})
                } else if Agent {
                    json!({"Id":"original-message","SessionId":"s","AgentId":"a","Sequence":"1","Input":Body["Input"],"Source":{"Kind":"Host"},"State":"Queued","CreatedAt":"2026-11-08T00:00:00Z"})
                } else if Cron {
                    json!({"Id":"original-cron","SessionId":"s","Request":Body,"State":"Scheduled","Recurring":true,"Durable":false,"Fold":"First","ExpiresAtUnixMs":0,"CreatedAtUnixMs":1,"NextDueUnixMs":60000,"TimezoneDatabaseVersion":"Fixture"})
                } else if Queued {
                    json!({"Id":"original-input","SessionId":"s","State":"Consumed","Request":Body,"RunId":"original-run","MessageId":"original-input","CreatedAt":"2026-11-07T00:00:00Z"})
                } else {
                    json!({"Id":"original-run","SessionId":"s","State":"Completed","CreatedAt":"2026-11-05T00:00:00Z"})
                }
            } else if Path == "/Api/V3/Sessions" {
                json!([{"Id":"s"}])
            } else if StartAgent && Path.ends_with("/Executions/original-execution") {
                if Seen.lock().unwrap().len() == 1 {
                    let Body=json!({"Error":{"Code":"Agent.NotFound","Class":"NotFound","Message":"simulated read failure after acceptance","Params":{},"RequestId":"Request","Retryable":false}}).to_string();
                    let _ = write!(
                        Socket,
                        "HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        Body.len(),
                        Body
                    );
                    continue;
                }
                json!({"Id":"original-execution","AgentId":"a","SessionId":"s","Origin":{"Kind":"Host"},"State":"Completed","Mode":"Background","Budget":{"MaxTurns":2,"MaxOutputTokens":256,"MaxTokensPerTurn":128,"TimeoutSeconds":60},"Usage":{"Turns":1,"OwnTokens":8,"ReservedTokens":0,"DelegatedTokens":0},"CreatedAt":"2026-11-08T00:00:00Z","UpdatedAt":"2026-11-08T00:00:00Z","DeadlineAt":"2026-11-08T00:01:00Z","ResultText":"original"})
            } else {
                json!({"Session":{"Id":"s","State":"Active","Recipe":{"Id":"r","Revision":1},"WorkspaceId":"w","CreatedAt":"2026-11-05T00:00:00Z","Cursor":"0","Lifetime":"Persistent","Activity":"Idle"},"Cursor":"0","Messages":[],"Runs":[],"Approvals":[],"ConfigSnapshot":{}})
            };
            let Body = Result.to_string();
            let _ = write!(
                Socket,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                Body.len(),
                Body
            );
        }
    })
}
fn SubmitWithLostResponse(Fixture: &RecoveryFixture) {
    let RecoveryKind {
        StartAgent,
        Agent,
        Queued,
        Cron,
    } = Fixture.Kind;
    let Path = &Fixture.Path;
    std::fs::write(
        Path,
        if StartAgent {json!({"Agent":"helper","Input":"Original","Origin":{"Kind":"Host"},"ContextMode":"Empty","Mode":"Background","Budget":{"MaxTurns":2,"MaxOutputTokens":256,"MaxTokensPerTurn":128,"TimeoutSeconds":60}})}else{json!({"Cron":"* * * * *","Prompt":"Original","Timezone":"UTC"})}.to_string(),
    )
    .unwrap();
    let CronArgs = Fixture.CronArgs();
    let StartArgs = Fixture.StartArgs();
    let First = Fixture.Cli(if StartAgent {
        &StartArgs
    } else if Agent {
        &["Agent", "Send", "s", "a", "Original"]
    } else if Cron {
        &CronArgs
    } else if Queued {
        &["Input", "Send", "s", "Original", "--priority", "Later"]
    } else {
        &["Run", "Start", "s", "Original", "--detach"]
    });
    assert!(!First.status.success());
}
fn InspectPendingRecord(Fixture: &RecoveryFixture) {
    let RecoveryKind {
        Agent,
        Queued,
        Cron,
        ..
    } = Fixture.Kind;
    let Pending = Fixture.Cli(if Agent {
        &["Agent", "Pending", "s"]
    } else if Cron {
        &["Cron", "Pending", "s"]
    } else if Queued {
        &["Input", "Pending", "s"]
    } else {
        &["Run", "Pending", "s"]
    });
    assert!(Pending.status.success(), "{Pending:?}");
    let Pending: Value = serde_json::from_slice(&Pending.stdout).unwrap();
    let Pending = if Queued || Cron || Agent {
        Pending["Pending"].clone()
    } else {
        Pending
    };
    if Queued {
        assert_eq!(Pending["Request"]["Priority"], "Later");
    }
    assert_eq!(
        if Agent {
            Pending["Request"]["Request"]["Input"].clone()
        } else {
            Pending["Request"][if Cron { "Prompt" } else { "Input" }].clone()
        },
        "Original"
    );
}
fn RefuseChangedRequest(Fixture: &RecoveryFixture) {
    let RecoveryKind {
        StartAgent,
        Agent,
        Queued,
        Cron,
    } = Fixture.Kind;
    let Path = &Fixture.Path;
    std::fs::write(
        Path,
        if StartAgent {json!({"Agent":"helper","Input":"changed","Origin":{"Kind":"Host"},"ContextMode":"Empty","Mode":"Background","Budget":{"MaxTurns":2,"MaxOutputTokens":256,"MaxTokensPerTurn":128,"TimeoutSeconds":60}})}else{json!({"Cron":"* * * * *","Prompt":"changed","Timezone":"UTC"})}.to_string(),
    )
    .unwrap();
    let CronArgs = Fixture.CronArgs();
    let StartArgs = Fixture.StartArgs();
    let Changed = Fixture.Cli(if StartAgent {
        &StartArgs
    } else if Agent {
        &["Agent", "Send", "s", "a", "Changed"]
    } else if Cron {
        &CronArgs
    } else if Queued {
        &["Input", "Send", "s", "Changed", "--priority", "Next"]
    } else {
        &["Run", "Start", "s", "Changed", "--detach"]
    });
    assert!(!Changed.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&Changed.stdout).unwrap()["Error"]["Code"],
        "Submission.Pending"
    );
}
fn RetryWithOriginalKey(Fixture: &RecoveryFixture) {
    let RecoveryKind {
        StartAgent,
        Agent,
        Queued,
        Cron,
    } = Fixture.Kind;
    let Retry = Fixture.Cli(if Agent {
        &["Agent", "Retry", "s"]
    } else if Cron {
        &["Cron", "Retry", "s"]
    } else if Queued {
        &["Input", "Retry", "s"]
    } else {
        &["Run", "Retry", "s", "--detach"]
    });
    assert!(
        Retry.status.success(),
        "{}",
        String::from_utf8_lossy(&Retry.stdout)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&Retry.stdout).unwrap()
            [if StartAgent { "ExecutionId" } else { "Id" }],
        if StartAgent {
            "original-execution"
        } else if Agent {
            "original-message"
        } else if Cron {
            "original-cron"
        } else if Queued {
            "original-input"
        } else {
            "original-run"
        }
    );
}
fn ConfirmPendingCleared(Fixture: &RecoveryFixture) {
    let RecoveryKind {
        Agent,
        Queued,
        Cron,
        ..
    } = Fixture.Kind;
    let Clear: Value = serde_json::from_slice(
        &Fixture
            .Cli(if Agent {
                &["Agent", "Pending", "s"]
            } else if Cron {
                &["Cron", "Pending", "s"]
            } else if Queued {
                &["Input", "Pending", "s"]
            } else {
                &["Run", "Pending", "s"]
            })
            .stdout,
    )
    .unwrap();
    assert_eq!(
        if Queued || Cron || Agent {
            Clear["Pending"].clone()
        } else {
            Clear
        },
        Value::Null
    );
}
fn StopRecoveryFixture(Fixture: RecoveryFixture) {
    let RecoveryFixture {
        Calls,
        Stop,
        Server,
        ..
    } = Fixture;
    Stop.store(true, std::sync::atomic::Ordering::SeqCst);
    Server.join().unwrap();
    let Calls = Calls.lock().unwrap();
    assert_eq!(Calls.len(), 2);
    assert_eq!(Calls[0], Calls[1]);
}
