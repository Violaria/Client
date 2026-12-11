use ArmillaryCli::{
    App::Submission::SubmissionRequest,
    TerminalJob::{self, Filter::Filter, Intent::Mutation, Screen::Screen},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn Observation(Bytes: &[u8], After: usize) -> Value {
    json!({"Value":{"Identity":{"Version":"1","InstanceId":"holder","SessionId":"s","JobId":"j","LaunchDigest":"a".repeat(64)},"State":"Running","Size":{"Rows":24,"Columns":80},"FirstCursor":After.to_string(),"NextCursor":(After+Bytes.len()).to_string(),"Data":STANDARD.encode(Bytes),"Gap":false,"AppliedSequence":"0","CancelRequested":false},"Text":"","Truncated":false})
}
#[test]
fn SharedControlsAndUnicodeRenderWithoutExternalControlStrings() {
    let Fixtures: Vec<Value> =
        serde_json::from_str(include_str!("../../fixtures/terminalJob.json")).unwrap();
    for Fixture in Fixtures {
        let mut Filter = Filter::default();
        let mut Screen = Screen::default();
        let mut Filtered = String::new();
        let mut Cursor = 0;
        for Data in Fixture["Chunks"].as_array().unwrap() {
            let Bytes = STANDARD.decode(Data.as_str().unwrap()).unwrap();
            Filtered.push_str(&Filter.Push(&Bytes, false));
            Screen
                .Accept(&Observation(&Bytes, Cursor), "s", "J")
                .unwrap();
            Cursor += Bytes.len();
        }
        assert_eq!(Filtered, Fixture["Filtered"], "{}", Fixture["Name"]);
        assert_eq!(
            Screen.Screen().contents(),
            Fixture["screen"],
            "{}",
            Fixture["Name"]
        );
        if Fixture["Name"] == "Color" {
            assert_eq!(
                Screen.Screen().cell(0, 0).unwrap().fgcolor(),
                vt100::Color::Idx(1)
            );
        }
    }
}
#[test]
fn LongStringsAreDiscardedAndGapsResetTheBoundedScreen() {
    let mut Filter = Filter::default();
    assert!(Filter.Push(b"\x1b]52;c;", false).is_empty());
    for _ in 0..200 {
        assert!(Filter.Push(&vec![b'A'; 65536], false).is_empty());
    }
    assert_eq!(Filter.Push(b"\x07safe", false), "Safe");
    let mut Screen = Screen::default();
    for Index in 0..16 {
        Screen
            .Accept(&Observation(&vec![b'x'; 65536], Index * 65536), "s", "J")
            .unwrap();
    }
    assert!(!Screen.Incomplete);
    Screen
        .Accept(&Observation(b"Z", 1048576), "s", "J")
        .unwrap();
    assert!(Screen.Incomplete);
    assert_eq!(Screen.Screen().contents(), "Z");
    let mut Gap = Observation(b"Tail", 1048580);
    Gap["Value"]["Gap"] = json!(true);
    Screen.Accept(&Gap, "s", "J").unwrap();
    assert_eq!(Screen.Screen().contents(), "Tail");
}
#[test]
fn MalformedBytesOwnersAndSequencesCannotChangeTheScreen() {
    let mut Screen = Screen::default();
    Screen.Accept(&Observation(b"Abc", 0), "s", "J").unwrap();
    for (Key, Value) in [
        ("FirstCursor", json!("2")),
        ("Gap", json!(true)),
        ("Data", json!("YQ")),
        ("Size", json!({"Rows":501,"Columns":80})),
        ("Unknown", json!(true)),
    ] {
        let mut Raw = Observation(b"", 3);
        Raw["Value"][Key] = Value;
        assert!(Screen.Accept(&Raw, "s", "J").is_err());
        assert_eq!(Screen.Screen().contents(), "Abc");
        assert_eq!(Screen.Cursor(), 3);
    }
    assert!(Screen.Accept(&Observation(b"", 3), "Other", "J").is_err());
    let mut Raw = Observation(b"", 3);
    Raw["Value"]["AppliedSequence"] = json!("2");
    Screen.Accept(&Raw, "s", "J").unwrap();
    assert!(Screen.Accept(&Observation(b"", 3), "s", "J").is_err());
}
fn Mutation() -> Mutation {
    let (View, _) = TerminalJob::Observation(&Observation(b"", 0), "s", "J").unwrap();
    Mutation {
        Identity: View.Identity.clone(),
        Request: TerminalJob::Request(&View, TerminalJob::Input("星月", true).unwrap()).unwrap(),
    }
}
fn Receipt(Mutation: &Mutation) -> Value {
    let mut Plan = json!({"JobId":"j","BindingDigest":"b".repeat(64),"Request":Mutation.Request});
    Plan.sort_all_objects();
    let Digest = format!("{:x}", Sha256::digest(serde_json::to_vec(&Plan).unwrap()));
    let mut View = Observation(b"", 0)["Value"].clone();
    View["AppliedSequence"] = json!(Mutation.Request.Sequence);
    json!({"Preview":{"Kind":"JobInteraction","Digest":Digest,"JobInteraction":Plan},"Value":View})
}
#[test]
fn ReceiptsBindRequestHolderSequenceAndResizeBeforeClearingIntent() {
    let Mutation = Mutation();
    assert!(Mutation.CustomReceipt(&Receipt(&Mutation), "s").unwrap());
    let mut Ack = Receipt(&Mutation);
    Ack["Value"]["Identity"]["InstanceId"] = json!("other");
    assert!(Mutation.CustomReceipt(&Ack, "s").is_err());
    let mut Ack = Receipt(&Mutation);
    Ack["Value"]["AppliedSequence"] = json!("2");
    assert!(Mutation.CustomReceipt(&Ack, "s").is_err());
    let mut Ack = Receipt(&Mutation);
    Ack["Preview"]["Digest"] = json!("c".repeat(64));
    assert!(Mutation.CustomReceipt(&Ack, "s").is_err());
    let mut Resized = Mutation.clone();
    Resized.Request.Operation = json!({"Kind":"Resize","Size":{"Rows":20,"Columns":60}});
    assert!(Resized.CustomReceipt(&Receipt(&Resized), "s").is_err());
    assert!(TerminalJob::Input("中".repeat(1366).as_str(), false).is_err());
    assert!(TerminalJob::Input("\x1b", false).is_err());
    let mut Stored = json!(Mutation);
    Stored["Identity"]["Unexpected"] = json!(true);
    assert!(Mutation::DecodeRequest(Stored).is_err());
}

use tokio::io::{AsyncReadExt, AsyncWriteExt};
async fn Request(Socket: &mut tokio::net::TcpStream) -> (String, Value) {
    let mut Bytes = vec![];
    loop {
        let mut Buffer = [0; 4096];
        let Count = Socket.read(&mut Buffer).await.unwrap();
        assert!(Count > 0);
        Bytes.extend_from_slice(&Buffer[..Count]);
        if let Some(End) = Bytes.windows(4).position(|Window| Window == b"\r\n\r\n") {
            let Headers = String::from_utf8_lossy(&Bytes[..End]).into_owned();
            let Size = Headers
                .lines()
                .find_map(|Line| {
                    Line.to_lowercase()
                        .strip_prefix("content-length: ")
                        .map(|Value| Value.parse::<usize>().unwrap())
                })
                .unwrap_or(0);
            if Bytes.len() >= End + 4 + Size {
                return (
                    Headers,
                    if Size == 0 {
                        Value::Null
                    } else {
                        serde_json::from_slice(&Bytes[End + 4..End + 4 + Size]).unwrap()
                    },
                );
            }
        }
    }
}
async fn Respond(Socket: &mut tokio::net::TcpStream, Status: &str, Value: Value) {
    let Body = Value.to_string();
    Socket.write_all(format!("HTTP/1.1 {Status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{Body}",Body.len()).as_bytes()).await.unwrap();
}

#[tokio::test]
async fn AllFailedTerminalReceiptsKeepTheOriginalDurableIntent() {
    use ArmillaryCli::{Ports::ClientPort, TerminalJob::Intent::Journal};
    let Dir = tempfile::tempdir().unwrap();
    let Token = Dir.path().join("token");
    ArmillaryCli::Durable::ReplaceFile(&Token, b"Fixture").unwrap();
    let Listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let Client = ClientPort::ConnectRemote(
        &format!("http://{}", Listener.local_addr().unwrap()),
        &Token,
    )
    .await
    .unwrap();
    let Original = Mutation();
    let Expected = Original.clone();
    let Server = tokio::spawn(async move {
        for Round in 0..4 {
            let (mut Meta, _) = Listener.accept().await.unwrap();
            let (Headers, _) = Request(&mut Meta).await;
            assert!(Headers.starts_with("GET /Api/V3/Meta "));
            Respond(&mut Meta, "200 OK", json!({"ServerInstanceId":"Host","SupportedProtocols":["2.0"],"Features":["terminalJobs"],"Limits":{}})).await;
            let (mut Socket, _) = Listener.accept().await.unwrap();
            let (Headers, Body) = Request(&mut Socket).await;
            assert!(Headers.starts_with("POST /Api/V3/Sessions/S/Jobs/J/Interactions "));
            assert_eq!(Body, json!(Expected.Request));
            match Round {
                0 => Respond(&mut Socket, "409 Conflict", json!({"Error":{"Code":"Job.InteractionConflict","Class":"Conflict","Message":"after effect","Params":{},"RequestId":"Request","Retryable":false}})).await,
                1 => {},
                2 => { let mut Ack = Receipt(&Expected); Ack["Value"]["AppliedSequence"] = json!("9"); Respond(&mut Socket, "200 OK", Ack).await; }
                _ => Respond(&mut Socket, "200 OK", Receipt(&Expected)).await,
            }
        }
    });
    for Round in 0..4 {
        let Journal = Journal::Open(Dir.path(), "host:actor:job", "s").unwrap();
        let Pending = Journal.Prepare(Original.clone(), None).unwrap();
        let mut Replacement = Original.clone();
        Replacement.Request.Operation = TerminalJob::Input("Other", false).unwrap();
        assert!(Journal.Prepare(Replacement, None).is_err());
        let Result = Journal.SubmitOwned(&Client, Pending).await;
        let Journal = Journal::Open(Dir.path(), "host:actor:job", "s").unwrap();
        if Round < 3 {
            assert!(Result.is_err());
            assert_eq!(Journal.Pending().unwrap().unwrap().Request, Original);
        } else {
            Result.unwrap();
            assert!(Journal.Pending().unwrap().is_none());
        }
    }
    Server.await.unwrap();
}

#[test]
fn OversizedTerminalJournalsAreRejectedBeforeDecoding() {
    use ArmillaryCli::TerminalJob::Intent::Journal;
    let Dir = tempfile::tempdir().unwrap();
    let Journal = Journal::Open(Dir.path(), "host:actor:job", "s").unwrap();
    Journal.Prepare(Mutation(), None).unwrap();
    let Path = std::fs::read_dir(Dir.path())
        .unwrap()
        .map(|Entry| Entry.unwrap().path())
        .find(|Path| {
            Path.extension()
                .is_some_and(|Extension| Extension == "Json")
        })
        .unwrap();
    std::fs::write(
        Path,
        vec![b' '; ArmillaryProtocol::LimitRequestBytes as usize + 1],
    )
    .unwrap();
    assert_eq!(Journal.Pending().unwrap_err().Code, "Submission.Storage");
}
