#[path = "Support/TestExecutable.rs"]
mod TestExecutable;
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

fn scenario(mode: &str) -> std::process::Output {
    timedScenario(mode).0
}
/// Runs `session watch` against a fixture server and returns its output with the
/// times at which the server accepted each event stream request.
fn timedScenario(mode: &str) -> (std::process::Output, Vec<Instant>) {
    let temp = tempfile::tempdir().unwrap();
    let token = temp.path().join("token");
    ArmillaryCli::Durable::ReplaceFile(&token, b"fixture").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    let streamRequests = Arc::new(Mutex::new(Vec::new()));
    let recorded = streamRequests.clone();
    let plain = mode == "reset-plain";
    let text = plain || mode == "escape" || mode == "approval";
    let mode = mode.to_string();
    let server = std::thread::spawn(move || {
        let mut streams = 0;
        while !stopped.load(Ordering::SeqCst) {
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
            while !bytes.windows(4).any(|window| window == b"\r\n\r\n") {
                let count = socket.read(&mut buffer).unwrap();
                if count == 0 {
                    break;
                }
                bytes.extend_from_slice(&buffer[..count]);
            }
            let request = String::from_utf8_lossy(&bytes);
            let path = request
                .lines()
                .next()
                .unwrap()
                .split_whitespace()
                .nth(1)
                .unwrap();
            let (status, kind, body) = if path == "/api/v2/auth" {
                ("200 OK", "application/json", identity().to_string())
            } else if path == "/api/v2/meta" {
                ("200 OK","application/json",json!({"serverInstanceId":"host","supportedProtocols":["2.0"],"features":[],"limits":{}}).to_string())
            } else if path == "/api/v2/sessions" {
                (
                    "200 OK",
                    "application/json",
                    json!([{"id":"s"}]).to_string(),
                )
            } else if path == "/api/v2/tools" {
                // The names and display keys are crossed: only the display key may decide the label.
                let definition = |name: &str, displayKey: &str| json!({"name":name,"description":"","inputSchema":{},"outputSchema":{},"sideEffect":"reconcile","implementationDigest":"a".repeat(64),"attributes":{"displayKey":displayKey,"approval":{"kind":"effect"},"scope":"both","capture":true,"selfRecorded":false}});
                (
                    "200 OK",
                    "application/json",
                    json!([
                        definition("Archive", "file.write"),
                        definition("Write", "worker")
                    ])
                    .to_string(),
                )
            } else if path.contains("/events?") {
                recorded.lock().unwrap().push(Instant::now());
                streams += 1;
                if mode.starts_with("reset") && streams == 1 {
                    ("409 Conflict","application/json",json!({"error":{"code":"events.resetRequired","class":"conflict","message":"pruned","params":{},"requestId":"request","retryable":false}}).to_string())
                } else if mode == "disconnect" && streams == 1 || mode == "outage" && streams <= 4 {
                    continue;
                } else if mode.starts_with("flap") && streams <= 3 {
                    // The stream opens and ends at once; only "flap-alive" delivers a frame first.
                    (
                        "200 OK",
                        "text/event-stream",
                        if mode == "flap-alive" {
                            ": alive\n\n"
                        } else {
                            ""
                        }
                        .to_string(),
                    )
                } else if mode == "approval" {
                    let approval = |sequence: u64, name: &str| json!({"protocolVersion":"2.0","sessionId":"s","runId":"r","sequence":sequence.to_string(),"eventId":format!("s:{sequence}"),"type":"approval.requested","payload":{"id":format!("approval-{sequence}"),"sessionId":"s","runId":"r","status":"pending","call":{"id":format!("call-{sequence}"),"name":name,"arguments":{"path":"notes.txt"}}}});
                    let end = json!({"protocolVersion":"2.0","sessionId":"s","runId":"r","sequence":"3","eventId":"s:3","type":"run.state","payload":{"runId":"r","state":"completed"}});
                    (
                        "200 OK",
                        "text/event-stream",
                        format!(
                            "id: s:1\nevent: armillary\ndata: {}\n\nid: s:2\nevent: armillary\ndata: {}\n\nid: s:3\nevent: armillary\ndata: {end}\n\n",
                            approval(1, "Archive"),
                            approval(2, "Write")
                        ),
                    )
                } else if mode == "escape" {
                    let delta = json!({"protocolVersion":"2.0","sessionId":"s","runId":"r","sequence":"1","eventId":"s:1","type":"model.text","payload":{"text":"safe\u{1b}[2J\u{1b}]0;owned\u{7}text"}});
                    let end = json!({"protocolVersion":"2.0","sessionId":"s","runId":"r","sequence":"2","eventId":"s:2","type":"run.state","payload":{"runId":"r","state":"completed"}});
                    (
                        "200 OK",
                        "text/event-stream",
                        format!(
                            "id: s:1\nevent: armillary\ndata: {delta}\n\nid: s:2\nevent: armillary\ndata: {end}\n\n"
                        ),
                    )
                } else {
                    let seq = if plain {
                        6
                    } else if mode == "reset" {
                        5
                    } else {
                        1
                    };
                    if mode.starts_with("reset") {
                        assert!(path.ends_with("after=4"));
                    }
                    let event = json!({"protocolVersion":"2.0","sessionId":"s","runId":"r","sequence":seq.to_string(),"eventId":format!("s:{seq}"),"type":if mode=="critical"{"future.critical"}else{"run.state"},"payload":{"runId":"r","state":"completed"}});
                    let prefix = if plain {
                        let committed = json!({"protocolVersion":"2.0","sessionId":"s","runId":"r","sequence":"5","eventId":"s:5","type":"message.committed","payload":{"id":"m2","role":"assistant","blocks":[{"kind":"text","text":"Complete recovered answer"}]}});
                        format!("id: s:5\nevent: armillary\ndata: {committed}\n\n")
                    } else {
                        String::new()
                    };
                    (
                        "200 OK",
                        "text/event-stream",
                        format!("{prefix}id: s:{seq}\nevent: armillary\ndata: {event}\n\n"),
                    )
                }
            } else {
                ("200 OK","application/json",json!({"session":{"id":"s","state":"active","recipe":{"id":"a","revision":1},"workspaceId":"w","createdAt":"2026-11-05T00:00:00Z","cursor":"4","lifetime":"persistent","activity":"idle"},"cursor":"4","messages":[{"id":"m1","role":"assistant","blocks":[{"kind":"text","text":"Persisted answer from snapshot"}]}],"runs":[{"id":"r","sessionId":"s","state":"running","createdAt":"2026-11-05T00:00:00Z"}],"approvals":[],"configSnapshot":{}}).to_string())
            };
            let _ = write!(
                socket,
                "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    let output = std::process::Command::new(TestExecutable::Cli())
        .args([
            "--server",
            &url,
            "--keyFile",
            token.to_str().unwrap(),
            if text { "--lang=en" } else { "--json" },
            "session",
            "watch",
            "s",
            "--run",
            "r",
        ])
        .env("XDG_CONFIG_HOME", temp.path().join("config"))
        .output()
        .unwrap();
    stop.store(true, Ordering::SeqCst);
    server.join().unwrap();
    let requests = streamRequests.lock().unwrap().clone();
    (output, requests)
}
/// The pauses between consecutive event stream requests.
fn gaps(requests: &[Instant]) -> Vec<Duration> {
    requests.windows(2).map(|pair| pair[1] - pair[0]).collect()
}
/// The identity a fixture server reports for the key it is sent.
fn identity() -> serde_json::Value {
    let access = serde_json::json!({"scopes":[],"grants":{"models":{"kind":"all"},"recipes":{"kind":"all"},"workspaces":{"kind":"all"}}});
    serde_json::json!({"principal":{"id":"owner","name":"Owner","status":"active","access":access,"createdAt":"2026-11-13T00:00:00Z"},"credential":{"kind":"key","keyId":"fixturekey0001"},"access":access})
}
#[test]
fn expiredCursorLoadsSnapshotThenObservesFromReplacementCursor() {
    let output = scenario("reset");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let records: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(records[0]["type"], "client.snapshot");
    assert_eq!(records[1]["sequence"], "5");
}
#[test]
fn disconnectedStreamRetriesWithoutAdvancingCursor() {
    let output = scenario("disconnect");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["sequence"],
        "1"
    );
}
#[test]
fn unknownCriticalEventIsFatal() {
    let output = scenario("critical");
    assert!(!output.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["error"]["code"],
        "protocol.criticalEvent"
    );
}
#[test]
fn plainRecoveryPrintsDurableHistoryAndCompleteCommittedAnswer() {
    let output = scenario("reset-plain");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("Persisted answer from snapshot"));
    assert!(text.contains("Complete recovered answer"));
}
#[test]
fn repeatedDisconnectsBackOffAndResumeInsteadOfEndingObservation() {
    let output = scenario("outage");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["sequence"],
        "1"
    );
}
#[test]
fn modelTextReachesTheTerminalWithoutControlCharacters() {
    let output = scenario("escape");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!output.stdout.contains(&0x1b) && !output.stdout.contains(&0x07));
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("safe[2J]0;ownedtext")
    );
}
#[test]
fn aLinkThatConnectsAndDropsBacksOffUntilAFrameArrives() {
    // Three silent streams are followed by pauses of 250, 500 and 1000 ms; three
    // that each deliver a keep-alive are followed by 250 ms every time. The pauses
    // are measured between the requests the server receives, so process start-up
    // and machine load do not count towards them.
    let (output, requests) = timedScenario("flap");
    assert!(output.status.success());
    let silent = gaps(&requests);
    assert_eq!(silent.len(), 3, "{silent:?}");
    for (gap, floor) in silent.iter().zip([250, 500, 1000]) {
        assert!(*gap >= Duration::from_millis(floor), "{silent:?}");
    }
    let (output, requests) = timedScenario("flap-alive");
    assert!(output.status.success());
    let alive = gaps(&requests);
    assert_eq!(alive.len(), 3, "{alive:?}");
    assert!(
        alive.iter().all(|gap| *gap >= Duration::from_millis(250)),
        "{alive:?}"
    );
    // An escalated backoff would wait at least 500 ms and then 1000 ms.
    assert!(alive[2] < Duration::from_millis(1000), "{alive:?}");
    assert!(alive[2] < silent[2], "{alive:?} {silent:?}");
}
#[test]
fn approvalsAreLabelledByTheDisplayKeyOfTheToolDefinition() {
    let output = scenario("approval");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap() + &String::from_utf8_lossy(&output.stderr);
    // "Archive" declares the display key of a file write; "Write" declares a
    // key this client has no text for and is shown by its own name.
    assert_eq!(
        text.matches("Write file · Tool arguments").count(),
        1,
        "{text}"
    );
    assert_eq!(text.matches("Write · Tool arguments").count(), 1, "{text}");
}
