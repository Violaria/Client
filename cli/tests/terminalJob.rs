use armillaryCli::{
    app::submission::SubmissionRequest,
    terminalJob::{self, filter::Filter, intent::Mutation, screen::Screen},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn observation(bytes: &[u8], after: usize) -> Value {
    json!({"value":{"identity":{"version":"1","instanceId":"holder","sessionId":"s","jobId":"j","launchDigest":"a".repeat(64)},"state":"running","size":{"rows":24,"columns":80},"firstCursor":after.to_string(),"nextCursor":(after+bytes.len()).to_string(),"data":STANDARD.encode(bytes),"gap":false,"appliedSequence":"0","cancelRequested":false},"text":"","truncated":false})
}
#[test]
fn sharedControlsAndUnicodeRenderWithoutExternalControlStrings() {
    let fixtures: Vec<Value> =
        serde_json::from_str(include_str!("../../fixtures/terminalJob.json")).unwrap();
    for fixture in fixtures {
        let mut filter = Filter::default();
        let mut screen = Screen::default();
        let mut filtered = String::new();
        let mut cursor = 0;
        for data in fixture["chunks"].as_array().unwrap() {
            let bytes = STANDARD.decode(data.as_str().unwrap()).unwrap();
            filtered.push_str(&filter.push(&bytes, false));
            screen
                .accept(&observation(&bytes, cursor), "s", "j")
                .unwrap();
            cursor += bytes.len();
        }
        assert_eq!(filtered, fixture["filtered"], "{}", fixture["name"]);
        assert_eq!(
            screen.screen().contents(),
            fixture["screen"],
            "{}",
            fixture["name"]
        );
        if fixture["name"] == "color" {
            assert_eq!(
                screen.screen().cell(0, 0).unwrap().fgcolor(),
                vt100::Color::Idx(1)
            );
        }
    }
}
#[test]
fn longStringsAreDiscardedAndGapsResetTheBoundedScreen() {
    let mut filter = Filter::default();
    assert!(filter.push(b"\x1b]52;c;", false).is_empty());
    for _ in 0..200 {
        assert!(filter.push(&vec![b'A'; 65536], false).is_empty());
    }
    assert_eq!(filter.push(b"\x07safe", false), "safe");
    let mut screen = Screen::default();
    for index in 0..16 {
        screen
            .accept(&observation(&vec![b'x'; 65536], index * 65536), "s", "j")
            .unwrap();
    }
    assert!(!screen.incomplete);
    screen
        .accept(&observation(b"z", 1048576), "s", "j")
        .unwrap();
    assert!(screen.incomplete);
    assert_eq!(screen.screen().contents(), "z");
    let mut gap = observation(b"tail", 1048580);
    gap["value"]["gap"] = json!(true);
    screen.accept(&gap, "s", "j").unwrap();
    assert_eq!(screen.screen().contents(), "tail");
}
#[test]
fn malformedBytesOwnersAndSequencesCannotChangeTheScreen() {
    let mut screen = Screen::default();
    screen.accept(&observation(b"abc", 0), "s", "j").unwrap();
    for (key, value) in [
        ("firstCursor", json!("2")),
        ("gap", json!(true)),
        ("data", json!("YQ")),
        ("size", json!({"rows":501,"columns":80})),
        ("unknown", json!(true)),
    ] {
        let mut raw = observation(b"", 3);
        raw["value"][key] = value;
        assert!(screen.accept(&raw, "s", "j").is_err());
        assert_eq!(screen.screen().contents(), "abc");
        assert_eq!(screen.cursor(), 3);
    }
    assert!(screen.accept(&observation(b"", 3), "other", "j").is_err());
    let mut raw = observation(b"", 3);
    raw["value"]["appliedSequence"] = json!("2");
    screen.accept(&raw, "s", "j").unwrap();
    assert!(screen.accept(&observation(b"", 3), "s", "j").is_err());
}
fn mutation() -> Mutation {
    let (view, _) = terminalJob::observation(&observation(b"", 0), "s", "j").unwrap();
    Mutation {
        identity: view.identity.clone(),
        request: terminalJob::request(&view, terminalJob::input("星月", true).unwrap()).unwrap(),
    }
}
fn receipt(mutation: &Mutation) -> Value {
    let mut plan = json!({"jobId":"j","bindingDigest":"b".repeat(64),"request":mutation.request});
    plan.sort_all_objects();
    let digest = format!("{:x}", Sha256::digest(serde_json::to_vec(&plan).unwrap()));
    let mut view = observation(b"", 0)["value"].clone();
    view["appliedSequence"] = json!(mutation.request.sequence);
    json!({"preview":{"kind":"jobInteraction","digest":digest,"jobInteraction":plan},"value":view})
}
#[test]
fn receiptsBindRequestHolderSequenceAndResizeBeforeClearingIntent() {
    let mutation = mutation();
    assert!(mutation.customReceipt(&receipt(&mutation), "s").unwrap());
    let mut ack = receipt(&mutation);
    ack["value"]["identity"]["instanceId"] = json!("other");
    assert!(mutation.customReceipt(&ack, "s").is_err());
    let mut ack = receipt(&mutation);
    ack["value"]["appliedSequence"] = json!("2");
    assert!(mutation.customReceipt(&ack, "s").is_err());
    let mut ack = receipt(&mutation);
    ack["preview"]["digest"] = json!("c".repeat(64));
    assert!(mutation.customReceipt(&ack, "s").is_err());
    let mut resized = mutation.clone();
    resized.request.operation = json!({"kind":"resize","size":{"rows":20,"columns":60}});
    assert!(resized.customReceipt(&receipt(&resized), "s").is_err());
    assert!(terminalJob::input("中".repeat(1366).as_str(), false).is_err());
    assert!(terminalJob::input("\x1b", false).is_err());
    let mut stored = json!(mutation);
    stored["identity"]["unexpected"] = json!(true);
    assert!(Mutation::decodeRequest(stored).is_err());
}

use tokio::io::{AsyncReadExt, AsyncWriteExt};
async fn request(socket: &mut tokio::net::TcpStream) -> (String, Value) {
    let mut bytes = vec![];
    loop {
        let mut buffer = [0; 4096];
        let count = socket.read(&mut buffer).await.unwrap();
        assert!(count > 0);
        bytes.extend_from_slice(&buffer[..count]);
        if let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            let headers = String::from_utf8_lossy(&bytes[..end]).into_owned();
            let size = headers
                .lines()
                .find_map(|line| {
                    line.to_lowercase()
                        .strip_prefix("content-length: ")
                        .map(|value| value.parse::<usize>().unwrap())
                })
                .unwrap_or(0);
            if bytes.len() >= end + 4 + size {
                return (
                    headers,
                    if size == 0 {
                        Value::Null
                    } else {
                        serde_json::from_slice(&bytes[end + 4..end + 4 + size]).unwrap()
                    },
                );
            }
        }
    }
}
async fn respond(socket: &mut tokio::net::TcpStream, status: &str, value: Value) {
    let body = value.to_string();
    socket.write_all(format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
}

#[tokio::test]
async fn allFailedTerminalReceiptsKeepTheOriginalDurableIntent() {
    use armillaryCli::{ports::ClientPort, terminalJob::intent::Journal};
    let dir = tempfile::tempdir().unwrap();
    let token = dir.path().join("token");
    std::fs::write(&token, "fixture").unwrap();
    std::fs::set_permissions(&token, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = ClientPort::remote(
        &format!("http://{}", listener.local_addr().unwrap()),
        &token,
    )
    .await
    .unwrap();
    let original = mutation();
    let expected = original.clone();
    let server = tokio::spawn(async move {
        for round in 0..4 {
            let (mut meta, _) = listener.accept().await.unwrap();
            let (headers, _) = request(&mut meta).await;
            assert!(headers.starts_with("GET /api/v2/meta "));
            respond(&mut meta, "200 OK", json!({"serverInstanceId":"host","supportedProtocols":["2.0"],"features":["terminalJobs"],"limits":{}})).await;
            let (mut socket, _) = listener.accept().await.unwrap();
            let (headers, body) = request(&mut socket).await;
            assert!(headers.starts_with("POST /api/v2/sessions/s/jobs/j/interactions "));
            assert_eq!(body, json!(expected.request));
            match round {
                0 => respond(&mut socket, "409 Conflict", json!({"error":{"code":"job.interactionConflict","class":"conflict","message":"after effect","params":{},"requestId":"request","retryable":false}})).await,
                1 => {},
                2 => { let mut ack = receipt(&expected); ack["value"]["appliedSequence"] = json!("9"); respond(&mut socket, "200 OK", ack).await; }
                _ => respond(&mut socket, "200 OK", receipt(&expected)).await,
            }
        }
    });
    for round in 0..4 {
        let journal = Journal::open(dir.path(), "host:actor:job", "s").unwrap();
        let pending = journal.prepare(original.clone(), None).unwrap();
        let mut replacement = original.clone();
        replacement.request.operation = terminalJob::input("other", false).unwrap();
        assert!(journal.prepare(replacement, None).is_err());
        let result = journal.submitOwned(&client, pending).await;
        let journal = Journal::open(dir.path(), "host:actor:job", "s").unwrap();
        if round < 3 {
            assert!(result.is_err());
            assert_eq!(journal.pending().unwrap().unwrap().request, original);
        } else {
            result.unwrap();
            assert!(journal.pending().unwrap().is_none());
        }
    }
    server.await.unwrap();
}

#[test]
fn oversizedTerminalJournalsAreRejectedBeforeDecoding() {
    use armillaryCli::terminalJob::intent::Journal;
    let dir = tempfile::tempdir().unwrap();
    let journal = Journal::open(dir.path(), "host:actor:job", "s").unwrap();
    journal.prepare(mutation(), None).unwrap();
    let path = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .unwrap();
    std::fs::write(
        path,
        vec![b' '; armillaryProtocol::LIMIT_REQUEST_BYTES as usize + 1],
    )
    .unwrap();
    assert_eq!(journal.pending().unwrap_err().code, "submission.storage");
}
