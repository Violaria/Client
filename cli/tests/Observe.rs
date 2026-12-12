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

fn Scenario(Mode: &str) -> std::process::Output {
    TimedScenario(Mode).0
}
/// Runs `session watch` against a fixture server and returns its output with the
/// times at which the server accepted each event stream request.
fn TimedScenario(Mode: &str) -> (std::process::Output, Vec<Instant>) {
    let Temp = tempfile::tempdir().unwrap();
    let Token = Temp.path().join("token");
    ArmillaryCli::Durable::ReplaceFile(&Token, b"Fixture").unwrap();
    let Listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let Url = format!("http://{}", Listener.local_addr().unwrap());
    Listener.set_nonblocking(true).unwrap();
    let Stop = Arc::new(AtomicBool::new(false));
    let Stopped = Stop.clone();
    let StreamRequests = Arc::new(Mutex::new(Vec::new()));
    let Recorded = StreamRequests.clone();
    let Plain = Mode == "Reset-plain";
    let Text = Plain || Mode == "Escape" || matches!(Mode, "Approval" | "UnknownLabel");
    let Mode = Mode.to_string();
    let Server = std::thread::spawn(move || {
        let mut Streams = 0;
        while !Stopped.load(Ordering::SeqCst) {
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
            while !Bytes.windows(4).any(|Window| Window == b"\r\n\r\n") {
                let Count = Socket.read(&mut Buffer).unwrap();
                if Count == 0 {
                    break;
                }
                Bytes.extend_from_slice(&Buffer[..Count]);
            }
            let Request = String::from_utf8_lossy(&Bytes);
            let Path = Request
                .lines()
                .next()
                .unwrap()
                .split_whitespace()
                .nth(1)
                .unwrap();
            let (Status, Kind, Body) = if Path == "/Api/V3/Auth" {
                ("200 OK", "application/json", Identity().to_string())
            } else if Path == "/Api/V3/Meta" {
                let Version = if Mode == "Unsupported" { "2.0" } else { "3.0" };
                ("200 OK","application/json",json!({"ServerInstanceId":"Host","SupportedProtocols":[Version],"Features":[],"Limits":{}}).to_string())
            } else if Path == "/Api/V3/Sessions" {
                (
                    "200 OK",
                    "application/json",
                    json!([{"Id":"s"}]).to_string(),
                )
            } else if Path == "/Api/V3/Tools" {
                // The names and display keys are crossed: only the display key may decide the label.
                let Definition = |Name: &str, DisplayKey: &str| json!({"Name":Name,"Description":"","InputSchema":{},"OutputSchema":{},"SideEffect":"Reconcile","ImplementationDigest":"a".repeat(64),"Attributes":{"DisplayKey":DisplayKey,"Approval":{"Kind":"Effect"},"Scope":"Both","Capture":true,"SelfRecorded":false}});
                (
                    "200 OK",
                    "application/json",
                    json!([
                        Definition("Archive", "File.Write"),
                        Definition("Write", "worker")
                    ])
                    .to_string(),
                )
            } else if Path.contains("/Events?") {
                Recorded.lock().unwrap().push(Instant::now());
                Streams += 1;
                if Mode.starts_with("Reset") && Streams == 1 {
                    ("409 Conflict","application/json",json!({"Error":{"Code":"Events.ResetRequired","Class":"Conflict","Message":"pruned","Params":{},"RequestId":"Request","Retryable":false}}).to_string())
                } else if Mode == "Disconnect" && Streams == 1 || Mode == "Outage" && Streams <= 4 {
                    continue;
                } else if Mode.starts_with("Flap") && Streams <= 3 {
                    // The stream opens and ends at once; only "Flap-alive" delivers a frame first.
                    (
                        "200 OK",
                        "text/event-stream",
                        if Mode == "Flap-alive" {
                            ": alive\n\n"
                        } else {
                            ""
                        }
                        .to_string(),
                    )
                } else if matches!(Mode.as_str(), "Approval" | "UnknownLabel") {
                    let Name = if Mode == "Approval" {
                        "Archive"
                    } else {
                        "Write"
                    };
                    let Approval = json!({
                        "ProtocolVersion":"3.0","SessionId":"s","RunId":"r",
                        "Sequence":"1","EventId":"s:1","Type":"Approval.Requested",
                        "Payload":{"Id":"approval-1","SessionId":"s","RunId":"r","Status":"Pending",
                            "Call":{"Id":"call-1","Name":Name,"Arguments":{"Path":"notes.txt"}}}
                    });
                    (
                        "200 OK",
                        "text/event-stream",
                        format!("id: s:1\nevent: armillary\ndata: {Approval}\n\n"),
                    )
                } else if Mode == "Escape" {
                    let Delta = json!({"ProtocolVersion":"3.0","SessionId":"s","RunId":"r","Sequence":"1","EventId":"s:1","Type":"Model.Text","Payload":{"Text":"safe\u{1b}[2J\u{1b}]0;owned\u{7}text"}});
                    let End = json!({"ProtocolVersion":"3.0","SessionId":"s","RunId":"r","Sequence":"2","EventId":"s:2","Type":"Run.State","Payload":{"RunId":"r","State":"Completed"}});
                    (
                        "200 OK",
                        "text/event-stream",
                        format!(
                            "id: s:1\nevent: armillary\ndata: {Delta}\n\nid: s:2\nevent: armillary\ndata: {End}\n\n"
                        ),
                    )
                } else {
                    let Seq = if Plain {
                        6
                    } else if Mode == "Reset" {
                        5
                    } else {
                        1
                    };
                    if Mode.starts_with("Reset") {
                        assert!(Path.ends_with("After=4"));
                    }
                    let Event = json!({"ProtocolVersion":"3.0","SessionId":"s","RunId":"r","Sequence":Seq.to_string(),"EventId":format!("s:{Seq}"),"Type":if Mode=="Critical"{"Future.Critical"}else{"Run.State"},"Payload":{"RunId":"r","State":"Completed"}});
                    let Prefix = if Plain {
                        let Committed = json!({"ProtocolVersion":"3.0","SessionId":"s","RunId":"r","Sequence":"5","EventId":"s:5","Type":"Message.Committed","Payload":{"Id":"m2","Role":"Assistant","Blocks":[{"Kind":"Text","Text":"Complete recovered answer"}]}});
                        format!("id: s:5\nevent: armillary\ndata: {Committed}\n\n")
                    } else {
                        String::new()
                    };
                    (
                        "200 OK",
                        "text/event-stream",
                        format!("{Prefix}id: s:{Seq}\nevent: armillary\ndata: {Event}\n\n"),
                    )
                }
            } else {
                ("200 OK","application/json",json!({"Session":{"Id":"s","State":"Active","Recipe":{"Id":"a","Revision":1},"WorkspaceId":"w","CreatedAt":"2026-11-05T00:00:00Z","Cursor":"4","Lifetime":"Persistent","Activity":"Idle"},"Cursor":"4","Messages":[{"Id":"m1","Role":"Assistant","Blocks":[{"Kind":"Text","Text":"Persisted answer from snapshot"}]}],"Runs":[{"Id":"r","SessionId":"s","State":"Running","CreatedAt":"2026-11-05T00:00:00Z"}],"Approvals":[],"ConfigSnapshot":{}}).to_string())
            };
            let _ = write!(
                Socket,
                "HTTP/1.1 {Status}\r\nContent-Type: {Kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{Body}",
                Body.len()
            );
        }
    });
    let Output = TestExecutable::Command()
        .args([
            "--server",
            &Url,
            "--keyFile",
            Token.to_str().unwrap(),
            if Text { "--lang=en" } else { "--json" },
            "Session",
            "Watch",
            "s",
            "--run",
            "r",
        ])
        .env("XDG_CONFIG_HOME", Temp.path().join("config"))
        .output()
        .unwrap();
    Stop.store(true, Ordering::SeqCst);
    Server.join().unwrap();
    let Requests = StreamRequests.lock().unwrap().clone();
    (Output, Requests)
}
/// The pauses between consecutive event stream requests.
fn Gaps(Requests: &[Instant]) -> Vec<Duration> {
    Requests.windows(2).map(|Pair| Pair[1] - Pair[0]).collect()
}
/// The identity a fixture server reports for the key it is sent.
fn Identity() -> serde_json::Value {
    let Access = serde_json::json!({"Scopes":[],"Grants":{"Models":{"Kind":"All"},"Recipes":{"Kind":"All"},"Workspaces":{"Kind":"All"}}});
    serde_json::json!({"Principal":{"Id":"owner","Name":"Owner","Status":"Active","Access":Access,"CreatedAt":"2026-11-13T00:00:00Z"},"Credential":{"Kind":"Key","KeyId":"fixturekey0001"},"Access":Access})
}
#[test]
fn UnsupportedProtocolStopsBeforeOpeningTheStream() {
    let (Output, Requests) = TimedScenario("Unsupported");
    assert!(!Output.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&Output.stdout).unwrap()["Error"]["Code"],
        "Protocol.UnsupportedVersion"
    );
    assert!(Requests.is_empty());
}
#[test]
fn ExpiredCursorLoadsSnapshotThenObservesFromReplacementCursor() {
    let Output = Scenario("Reset");
    assert!(
        Output.status.success(),
        "{}",
        String::from_utf8_lossy(&Output.stdout)
    );
    let Records: Vec<Value> = String::from_utf8(Output.stdout)
        .unwrap()
        .lines()
        .map(|Line| serde_json::from_str(Line).unwrap())
        .collect();
    assert_eq!(Records[0]["Type"], "Client.Snapshot");
    assert_eq!(Records[1]["Sequence"], "5");
}
#[test]
fn DisconnectedStreamRetriesWithoutAdvancingCursor() {
    let Output = Scenario("Disconnect");
    assert!(
        Output.status.success(),
        "{}",
        String::from_utf8_lossy(&Output.stdout)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&Output.stdout).unwrap()["Sequence"],
        "1"
    );
}
#[test]
fn UnknownCriticalEventIsFatal() {
    let Output = Scenario("Critical");
    assert!(!Output.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&Output.stdout).unwrap()["Error"]["Code"],
        "Protocol.CriticalEvent"
    );
}
#[test]
fn PlainRecoveryPrintsDurableHistoryAndCompleteCommittedAnswer() {
    let Output = Scenario("Reset-plain");
    assert!(
        Output.status.success(),
        "{}",
        String::from_utf8_lossy(&Output.stderr)
    );
    let Text = String::from_utf8(Output.stdout).unwrap();
    assert!(Text.contains("Persisted answer from snapshot"));
    assert!(Text.contains("Complete recovered answer"));
}
#[test]
fn RepeatedDisconnectsBackOffAndResumeInsteadOfEndingObservation() {
    let Output = Scenario("Outage");
    assert!(
        Output.status.success(),
        "{}",
        String::from_utf8_lossy(&Output.stdout)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&Output.stdout).unwrap()["Sequence"],
        "1"
    );
}
#[test]
fn ModelTextReachesTheTerminalWithoutControlCharacters() {
    let Output = Scenario("Escape");
    assert!(
        Output.status.success(),
        "{}",
        String::from_utf8_lossy(&Output.stderr)
    );
    assert!(!Output.stdout.contains(&0x1b) && !Output.stdout.contains(&0x07));
    assert!(
        String::from_utf8(Output.stdout)
            .unwrap()
            .contains("safe[2J]0;ownedtext")
    );
}
#[test]
fn ALinkThatConnectsAndDropsBacksOffUntilAFrameArrives() {
    // Three silent streams are followed by pauses of 250, 500 and 1000 ms; three
    // that each deliver a keep-alive are followed by 250 ms every time. The pauses
    // are measured between the requests the server receives, so process start-up
    // and machine load do not count towards them.
    let (Output, Requests) = TimedScenario("Flap");
    assert!(Output.status.success());
    let Silent = Gaps(&Requests);
    assert_eq!(Silent.len(), 3, "{Silent:?}");
    for (Gap, Floor) in Silent.iter().zip([250, 500, 1000]) {
        assert!(*Gap >= Duration::from_millis(Floor), "{Silent:?}");
    }
    let (Output, Requests) = TimedScenario("Flap-alive");
    assert!(Output.status.success());
    let Alive = Gaps(&Requests);
    assert_eq!(Alive.len(), 3, "{Alive:?}");
    assert!(
        Alive.iter().all(|Gap| *Gap >= Duration::from_millis(250)),
        "{Alive:?}"
    );
    // An escalated backoff would wait at least 500 ms and then 1000 ms.
    assert!(Alive[2] < Duration::from_millis(1000), "{Alive:?}");
    assert!(Alive[2] < Silent[2], "{Alive:?} {Silent:?}");
}
#[test]
fn ApprovalsAreLabelledByTheDisplayKeyOfTheToolDefinition() {
    // Without a terminal the watcher exits at the first pending approval.
    for (Mode, Expected) in [
        ("Approval", "Write file · Tool arguments"),
        ("UnknownLabel", "Write · Tool arguments"),
    ] {
        let Output = Scenario(Mode);
        let Text =
            String::from_utf8(Output.stdout).unwrap() + &String::from_utf8_lossy(&Output.stderr);
        assert!(Output.status.success(), "{Text}");
        let Labels: Vec<_> = Text
            .lines()
            .filter(|Line| Line.contains("Tool arguments"))
            .collect();
        assert_eq!(Labels, [Expected], "{Text}");
    }
}
