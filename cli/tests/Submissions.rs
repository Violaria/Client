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
fn identity() -> serde_json::Value {
    let access = serde_json::json!({"scopes":[],"grants":{"models":{"kind":"all"},"recipes":{"kind":"all"},"workspaces":{"kind":"all"}}});
    serde_json::json!({"principal":{"id":"owner","name":"Owner","status":"active","access":access,"createdAt":"2026-11-13T00:00:00Z"},"credential":{"kind":"key","keyId":"fixturekey0001"},"access":access})
}
#[test]
fn controlValuesSurviveExplicitRetryAndDurableIntent() {
    let snapshot = json!({"runs":[{"id":"run","controls":{"topK":23,"thinking":false}}]});
    let request = ArmillaryCli::App::Submission::runRequest(
        "retry".into(),
        Some("run".into()),
        Some(&snapshot),
    )
    .unwrap();
    assert_eq!(json!(request.controls), snapshot["runs"][0]["controls"]);
    let dir = tempfile::tempdir().unwrap();
    let state = Submission::open(dir.path(), "host", "session").unwrap();
    let original = state.prepare(request.clone(), None).unwrap();
    let mut changed = request;
    changed.controls = None;
    assert_eq!(
        state.prepare(changed, None).unwrap_err().code,
        "submission.pending"
    );
    drop(state);
    let restored = Submission::open(dir.path(), "host", "session").unwrap();
    assert_eq!(
        restored.pending().unwrap().unwrap().request,
        original.request
    );
}

#[test]
fn workflowRetryPreservesSelectorAndOriginalInput() {
    let snapshot = json!({"runs":[{"id":"run","state":"interrupted","workflow":{"workflow":"audit","input":{"source":"original"}}}]});
    let request = ArmillaryCli::App::Submission::runRequest(
        "retry note".into(),
        Some("run".into()),
        Some(&snapshot),
    )
    .unwrap();
    assert_eq!(json!(request.workflow), snapshot["runs"][0]["workflow"]);
    let temp = tempfile::tempdir().unwrap();
    let state = Submission::open(temp.path(), "host", "session").unwrap();
    state.prepare(request.clone(), None).unwrap();
    let mut changed = request;
    changed.workflow = None;
    assert_eq!(
        state.prepare(changed, None).unwrap_err().code,
        "submission.pending"
    );
}

#[test]
fn durableIntentIsPrivateExclusiveAndCannotBeOverwritten() {
    let temp = tempfile::tempdir().unwrap();
    let store = Submission::open(temp.path(), "remote:host", "s").unwrap();
    assert_eq!(
        Submission::open(temp.path(), "remote:host", "s")
            .err()
            .unwrap()
            .code,
        "submission.busy"
    );
    let request = RunRequest {
        compactionWindow: None,
        controls: None,
        compaction: None,
        skill: None,
        workflow: None,
        input: "original".into(),
        attemptOf: None,
        attachments: None,
    };
    let saved = store.prepare(request.clone(), None).unwrap();
    assert_eq!(
        store
            .prepare(request.clone(), Some("different".into()))
            .unwrap_err()
            .code,
        "submission.pending"
    );
    drop(store);
    let restarted = Submission::open(temp.path(), "remote:host", "s").unwrap();
    assert_eq!(restarted.prepare(request, None).unwrap().key, saved.key);
    assert!(
        Submission::open(temp.path(), "local:host", "s")
            .unwrap()
            .pending()
            .unwrap()
            .is_none()
    );
    let file = std::fs::read_dir(temp.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    std::fs::write(file, b"broken").unwrap();
    assert_eq!(restarted.pending().unwrap_err().code, "submission.storage");
}

#[test]
fn newCliProcessRetriesAcceptedRequestWithoutAnotherRun() {
    requestRecovery("run");
}
#[test]
fn newCliProcessRetriesQueuedTextWithOriginalPriorityAndIdentity() {
    requestRecovery("input");
}
#[test]
fn newCliProcessRetriesScheduleCreationWithoutDuplicate() {
    requestRecovery("cron");
}
#[test]
fn newCliProcessRetriesAgentMessageWithOriginalTargetAndKey() {
    requestRecovery("agent");
}
#[test]
fn acceptedAgentWithFailedOwnerLookupRetainsOriginalIntent() {
    requestRecovery("agent-start");
}
#[derive(Clone, Copy)]
struct RecoveryKind {
    startAgent: bool,
    agent: bool,
    queued: bool,
    cron: bool,
}
struct RecoveryFixture {
    kind: RecoveryKind,
    temp: tempfile::TempDir,
    token: std::path::PathBuf,
    url: String,
    path: std::path::PathBuf,
    calls: Arc<Mutex<Vec<(String, Value)>>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    server: std::thread::JoinHandle<()>,
}
impl RecoveryFixture {
    fn cli(&self, args: &[&str]) -> std::process::Output {
        std::process::Command::new(TestExecutable::Cli())
            .args([
                "--server",
                &self.url,
                "--keyFile",
                self.token.to_str().unwrap(),
                "--json",
            ])
            .args(args)
            .env("XDG_STATE_HOME", self.temp.path().join("state"))
            .env("XDG_CONFIG_HOME", self.temp.path().join("config"))
            .output()
            .unwrap()
    }
    fn cronArgs(&self) -> [&str; 5] {
        ["cron", "create", "s", "--file", self.path.to_str().unwrap()]
    }
    fn startArgs(&self) -> [&str; 5] {
        ["agent", "start", "s", "--file", self.path.to_str().unwrap()]
    }
}
fn requestRecovery(kind: &str) {
    let startAgent = kind == "agent-start";
    let kind = RecoveryKind {
        startAgent,
        agent: kind == "agent" || startAgent,
        queued: kind == "input",
        cron: kind == "cron",
    };
    let fixture = startRecoveryFixture(kind);
    submitWithLostResponse(&fixture);
    inspectPendingRecord(&fixture);
    refuseChangedRequest(&fixture);
    retryWithOriginalKey(&fixture);
    confirmPendingCleared(&fixture);
    stopRecoveryFixture(fixture);
}
fn startRecoveryFixture(kind: RecoveryKind) -> RecoveryFixture {
    let temp = tempfile::tempdir().unwrap();
    let token = temp.path().join("token");
    ArmillaryCli::Durable::ReplaceFile(&token, b"fixture").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let calls = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
    let seen = calls.clone();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stopped = stop.clone();
    let server = serveRecoveryRequests(kind, listener, seen, stopped);
    let path = temp.path().join("request.json");
    RecoveryFixture {
        kind,
        temp,
        token,
        url,
        path,
        calls,
        stop,
        server,
    }
}
fn serveRecoveryRequests(
    kind: RecoveryKind,
    listener: TcpListener,
    seen: Arc<Mutex<Vec<(String, Value)>>>,
    stopped: Arc<std::sync::atomic::AtomicBool>,
) -> std::thread::JoinHandle<()> {
    let RecoveryKind {
        startAgent,
        agent,
        queued,
        cron,
    } = kind;
    std::thread::spawn(move || {
        while !stopped.load(std::sync::atomic::Ordering::SeqCst) {
            let (mut socket, _) = match listener.accept() {
                Ok(connection) => connection,
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
            };
            // Winsock passes the listener's nonblocking mode to the accepted socket.
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut bytes = Vec::new();
            let mut buffer = [0; 4096];
            let end = loop {
                let count = socket.read(&mut buffer).unwrap();
                if count == 0 {
                    break None;
                }
                bytes.extend_from_slice(&buffer[..count]);
                if let Some(headerEnd) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
                    break Some(headerEnd + 4);
                }
            };
            let Some(end) = end else { continue };
            let headers = String::from_utf8_lossy(&bytes[..end]).to_lowercase();
            let size = headers
                .lines()
                .find_map(|line| line.strip_prefix("content-length: "))
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(0);
            while bytes.len() < end + size {
                let count = socket.read(&mut buffer).unwrap();
                bytes.extend_from_slice(&buffer[..count]);
            }
            let path = headers
                .lines()
                .next()
                .unwrap()
                .split_whitespace()
                .nth(1)
                .unwrap();
            let result = if path == "/api/v2/auth" {
                identity()
            } else if path == "/api/v2/meta" {
                json!({"serverInstanceId":"fixture-host","supportedProtocols":["2.0"],"features":["sessionAgents"],"limits":{}})
            } else if path.ends_with(if startAgent {
                "/agents"
            } else if agent {
                "/agents/a/inbox"
            } else if cron {
                "/crons"
            } else if queued {
                "/inputs"
            } else {
                "/runs"
            }) {
                let key = headers
                    .lines()
                    .find_map(|line| line.strip_prefix("idempotency-key: "))
                    .unwrap()
                    .to_string();
                let body: Value = serde_json::from_slice(&bytes[end..end + size]).unwrap();
                let mut requests = seen.lock().unwrap();
                requests.push((key, body.clone()));
                if requests.len() == 1 && !startAgent {
                    continue;
                } // Accept once and lose the first response.
                if startAgent {
                    use sha2::{Digest, Sha256};
                    let mut receiptBody = json!({"operation":"start","request":body});
                    receiptBody.sort_all_objects();
                    json!({"agentId":"a","executionId":"original-execution","requestDigest":format!("{:x}",Sha256::digest(serde_json::to_vec(&receiptBody).unwrap()))})
                } else if agent {
                    json!({"id":"original-message","sessionId":"s","agentId":"a","sequence":"1","input":body["input"],"source":{"kind":"host"},"state":"queued","createdAt":"2026-11-08T00:00:00Z"})
                } else if cron {
                    json!({"id":"original-cron","sessionId":"s","request":body,"state":"scheduled","recurring":true,"durable":false,"fold":"first","expiresAtUnixMs":0,"createdAtUnixMs":1,"nextDueUnixMs":60000,"timezoneDatabaseVersion":"fixture"})
                } else if queued {
                    json!({"id":"original-input","sessionId":"s","state":"consumed","request":body,"runId":"original-run","messageId":"original-input","createdAt":"2026-11-07T00:00:00Z"})
                } else {
                    json!({"id":"original-run","sessionId":"s","state":"completed","createdAt":"2026-11-05T00:00:00Z"})
                }
            } else if path == "/api/v2/sessions" {
                json!([{"id":"s"}])
            } else if startAgent && path.ends_with("/executions/original-execution") {
                if seen.lock().unwrap().len() == 1 {
                    let body=json!({"error":{"code":"agent.notFound","class":"notFound","message":"simulated read failure after acceptance","params":{},"requestId":"request","retryable":false}}).to_string();
                    let _ = write!(
                        socket,
                        "HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    continue;
                }
                json!({"id":"original-execution","agentId":"a","sessionId":"s","origin":{"kind":"host"},"state":"completed","mode":"background","budget":{"maxTurns":2,"maxOutputTokens":256,"maxTokensPerTurn":128,"timeoutSeconds":60},"usage":{"turns":1,"ownTokens":8,"reservedTokens":0,"delegatedTokens":0},"createdAt":"2026-11-08T00:00:00Z","updatedAt":"2026-11-08T00:00:00Z","deadlineAt":"2026-11-08T00:01:00Z","resultText":"original"})
            } else {
                json!({"session":{"id":"s","state":"active","recipe":{"id":"r","revision":1},"workspaceId":"w","createdAt":"2026-11-05T00:00:00Z","cursor":"0","lifetime":"persistent","activity":"idle"},"cursor":"0","messages":[],"runs":[],"approvals":[],"configSnapshot":{}})
            };
            let body = result.to_string();
            let _ = write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
        }
    })
}
fn submitWithLostResponse(fixture: &RecoveryFixture) {
    let RecoveryKind {
        startAgent,
        agent,
        queued,
        cron,
    } = fixture.kind;
    let path = &fixture.path;
    std::fs::write(
        path,
        if startAgent {json!({"agent":"helper","input":"original","origin":{"kind":"host"},"contextMode":"empty","mode":"background","budget":{"maxTurns":2,"maxOutputTokens":256,"maxTokensPerTurn":128,"timeoutSeconds":60}})}else{json!({"cron":"* * * * *","prompt":"original","timezone":"UTC"})}.to_string(),
    )
    .unwrap();
    let cronArgs = fixture.cronArgs();
    let startArgs = fixture.startArgs();
    let first = fixture.cli(if startAgent {
        &startArgs
    } else if agent {
        &["agent", "send", "s", "a", "original"]
    } else if cron {
        &cronArgs
    } else if queued {
        &["input", "send", "s", "original", "--priority", "later"]
    } else {
        &["run", "start", "s", "original", "--detach"]
    });
    assert!(!first.status.success());
}
fn inspectPendingRecord(fixture: &RecoveryFixture) {
    let RecoveryKind {
        agent,
        queued,
        cron,
        ..
    } = fixture.kind;
    let pending = fixture.cli(if agent {
        &["agent", "pending", "s"]
    } else if cron {
        &["cron", "pending", "s"]
    } else if queued {
        &["input", "pending", "s"]
    } else {
        &["run", "pending", "s"]
    });
    assert!(pending.status.success());
    let pending: Value = serde_json::from_slice(&pending.stdout).unwrap();
    let pending = if queued || cron || agent {
        pending["pending"].clone()
    } else {
        pending
    };
    if queued {
        assert_eq!(pending["request"]["priority"], "later");
    }
    assert_eq!(
        if agent {
            pending["request"]["request"]["input"].clone()
        } else {
            pending["request"][if cron { "prompt" } else { "input" }].clone()
        },
        "original"
    );
}
fn refuseChangedRequest(fixture: &RecoveryFixture) {
    let RecoveryKind {
        startAgent,
        agent,
        queued,
        cron,
    } = fixture.kind;
    let path = &fixture.path;
    std::fs::write(
        path,
        if startAgent {json!({"agent":"helper","input":"changed","origin":{"kind":"host"},"contextMode":"empty","mode":"background","budget":{"maxTurns":2,"maxOutputTokens":256,"maxTokensPerTurn":128,"timeoutSeconds":60}})}else{json!({"cron":"* * * * *","prompt":"changed","timezone":"UTC"})}.to_string(),
    )
    .unwrap();
    let cronArgs = fixture.cronArgs();
    let startArgs = fixture.startArgs();
    let changed = fixture.cli(if startAgent {
        &startArgs
    } else if agent {
        &["agent", "send", "s", "a", "changed"]
    } else if cron {
        &cronArgs
    } else if queued {
        &["input", "send", "s", "changed", "--priority", "next"]
    } else {
        &["run", "start", "s", "changed", "--detach"]
    });
    assert!(!changed.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&changed.stdout).unwrap()["error"]["code"],
        "submission.pending"
    );
}
fn retryWithOriginalKey(fixture: &RecoveryFixture) {
    let RecoveryKind {
        startAgent,
        agent,
        queued,
        cron,
    } = fixture.kind;
    let retry = fixture.cli(if agent {
        &["agent", "retry", "s"]
    } else if cron {
        &["cron", "retry", "s"]
    } else if queued {
        &["input", "retry", "s"]
    } else {
        &["run", "retry", "s", "--detach"]
    });
    assert!(
        retry.status.success(),
        "{}",
        String::from_utf8_lossy(&retry.stdout)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&retry.stdout).unwrap()
            [if startAgent { "executionId" } else { "id" }],
        if startAgent {
            "original-execution"
        } else if agent {
            "original-message"
        } else if cron {
            "original-cron"
        } else if queued {
            "original-input"
        } else {
            "original-run"
        }
    );
}
fn confirmPendingCleared(fixture: &RecoveryFixture) {
    let RecoveryKind {
        agent,
        queued,
        cron,
        ..
    } = fixture.kind;
    let clear: Value = serde_json::from_slice(
        &fixture
            .cli(if agent {
                &["agent", "pending", "s"]
            } else if cron {
                &["cron", "pending", "s"]
            } else if queued {
                &["input", "pending", "s"]
            } else {
                &["run", "pending", "s"]
            })
            .stdout,
    )
    .unwrap();
    assert_eq!(
        if queued || cron || agent {
            clear["pending"].clone()
        } else {
            clear
        },
        Value::Null
    );
}
fn stopRecoveryFixture(fixture: RecoveryFixture) {
    let RecoveryFixture {
        calls,
        stop,
        server,
        ..
    } = fixture;
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    server.join().unwrap();
    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
}
