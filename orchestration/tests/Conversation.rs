//! A second client drives the same workflow and port as the interactive client.
use ArmillaryClientCore::{
    Observation::Update,
    Ports::ClientPort,
    Submission::{InputSubmission, Submission},
    Transport::Client,
};
use ArmillaryClientOrchestration::{
    Conversation,
    Dialogue::Dialogue,
    Outbox::{Prepared, Withdrawn},
    Sessions::Notice,
};
use ArmillaryProtocol::{InputPriority, RunState};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

const Time: &str = "2026-11-05T00:00:00Z";
fn Snapshot(Id: &str) -> Value {
    json!({"Session":{"Id":Id,"State":"Active","Recipe":{"Id":"a","Revision":1},"WorkspaceId":"w","CreatedAt":Time,"Cursor":"0","Lifetime":"Persistent","Activity":"Idle"},"Cursor":"0","Messages":[],"Runs":[],"Approvals":[],"ConfigSnapshot":{}})
}
fn View(Id: &str) -> Value {
    let mut View = json!({"Id":Id,"SessionId":"s","RunId":"r","Status":"Pending","Call":{"Id":Id,"Name":"Write","Arguments":{}}});
    if Id == "ask" {
        View["Call"] = json!({"Id":"ask","Name":"AskUserQuestion","Arguments":{"Questions":[{"Question":"Proceed?","Options":[{"Label":"yes"},{"Label":"no"}]}]}});
    } else {
        View["Preview"] = json!({"Kind":"FileChange","Digest":"a".repeat(64),"FileChange":{"Path":"a.txt","Operation":"Replace","BeforeVersion":"b".repeat(64),"BeforeSha256":"b".repeat(64),"AfterSha256":"c".repeat(64),"BeforeSize":"0","AfterSize":"1","Diff":"+a"}});
    }
    View
}
fn Recorded(Id: &str) -> Value {
    let mut Answer = View(Id);
    Answer["Status"] = json!("Approved");
    Answer
}
fn Event(Sequence: u64, Kind: &str, Payload: Value) -> Value {
    json!({"ProtocolVersion":"3.0","SessionId":"s","RunId":"r","Sequence":Sequence.to_string(),"EventId":format!("s:{Sequence}"),"Type":Kind,"Payload":Payload})
}
fn Frame(Event: Value) -> String {
    let Id = Event["EventId"].as_str().unwrap();
    format!("id: {Id}\nevent: armillary\ndata: {Event}\n\n")
}
async fn Serve(Listener: TcpListener) {
    let mut Queue = Value::Null;
    let mut Streams = 0;
    loop {
        let (Socket, _) = Listener.accept().await.unwrap();
        let mut Reader = BufReader::new(Socket);
        let mut Line = String::new();
        Reader.read_line(&mut Line).await.unwrap();
        let Path = Line
            .split_whitespace()
            .nth(1)
            .unwrap()
            .strip_prefix("/Api/V3/")
            .unwrap()
            .to_owned();
        let mut Length = 0;
        let mut Key = false;
        loop {
            Line.clear();
            assert!(Reader.read_line(&mut Line).await.unwrap() > 0);
            if Line == "\r\n" {
                break;
            }
            let (Header, Value) = Line.split_once(':').unwrap();
            if Header.eq_ignore_ascii_case("content-length") {
                Length = Value.trim().parse().unwrap();
            }
            if Header.eq_ignore_ascii_case("idempotency-key") {
                Key = !Value.trim().is_empty();
            }
        }
        let mut Bytes = vec![0; Length];
        Reader.read_exact(&mut Bytes).await.unwrap();
        let Body: Value = if Length == 0 {
            Value::Null
        } else {
            serde_json::from_slice(&Bytes).unwrap()
        };
        let mut Kind = "application/json";
        let Reply = match Path.as_str() {
            "Sessions/s" => Snapshot("s").to_string(),
            "Sessions/other" => Snapshot("other").to_string(),
            "Sessions/bad" => Snapshot("wrong").to_string(),
            "Sessions/s/Runs" => {
                assert!(Key);
                assert_eq!(Body["Input"], "hello");
                json!({"SessionId":"s","Id":"r","CreatedAt":Time,"State":"Queued"}).to_string()
            }
            "Sessions/s/Inputs" => {
                assert!(Key);
                assert_eq!(Body["WhenOnline"], true);
                Queue = json!({"Id":"q","SessionId":"s","State":"Pending","Request":Body,"CreatedAt":Time});
                Queue.to_string()
            }
            "Sessions/s/Inputs/q/Withdraw" => {
                Queue["State"] = json!("Withdrawn");
                Queue.to_string()
            }
            "Sessions/s/Events?After=0" => {
                Kind = "text/event-stream";
                Streams += 1;
                if Streams == 1 {
                    String::new()
                } else {
                    Frame(Event(
                        1,
                        "Run.Accepted",
                        json!({"RunId":"r","State":"Queued"}),
                    )) + &Frame(Event(2, "Approval.Requested", View("write")))
                }
            }
            "Approvals/write" => {
                assert_eq!(Body["PreviewDigest"], "a".repeat(64));
                assert_eq!(Body["Decision"], "Approve");
                Recorded("write").to_string()
            }
            "Sessions/s/Events?After=2" => {
                Kind = "text/event-stream";
                Frame(Event(3, "Approval.Decided", Recorded("write")))
                    + &Frame(Event(4, "Approval.Requested", View("ask")))
            }
            "Approvals/ask" => {
                assert_eq!(Body["Answers"], json!(["yes"]));
                Recorded("ask").to_string()
            }
            "Sessions/s/Events?After=4" => {
                Kind = "text/event-stream";
                Frame(Event(5, "Approval.Decided", Recorded("ask")))
                    + &Frame(Event(
                        6,
                        "Message.Committed",
                        json!({"Id":"m","Role":"Assistant","Blocks":[{"Kind":"Text","Text":"done"}]}),
                    ))
                    + &Frame(Event(
                        7,
                        "Run.State",
                        json!({"RunId":"r","State":"Completed"}),
                    ))
            }
            _ => panic!("Unexpected request {Path}"),
        };
        let Header = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {Kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            Reply.len()
        );
        Reader
            .get_mut()
            .write_all((Header + &Reply).as_bytes())
            .await
            .unwrap();
        if Path == "Sessions/other" {
            return;
        }
    }
}
#[tokio::test]
async fn HeadlessSession() {
    let Listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let Client = ClientPort(
        Client::WithKey(
            &format!("http://{}", Listener.local_addr().unwrap()),
            "fixture",
        )
        .unwrap(),
    );
    let Server = tokio::spawn(Serve(Listener));
    tokio::time::timeout(std::time::Duration::from_secs(12), Exercise(&Client))
        .await
        .unwrap();
    Server.await.unwrap();
}
async fn Exercise(Client: &ClientPort) {
    let mut Chat = Conversation::Open(Client, "s").await.unwrap();
    let Dir = tempfile::tempdir().unwrap();
    let Journal = Submission::Open(Dir.path(), "host", "s").unwrap();
    let Request = Chat.Message("hello".into()).unwrap();
    Prepared::New(Journal, Some(Request), None)
        .unwrap()
        .Send(Client)
        .await
        .unwrap();
    let mut Events = Chat.Follow(Client);
    let Next = Events.Next().await.unwrap();
    assert!(matches!(
        Chat.Apply(Next).unwrap().as_slice(),
        [Notice::Reconnecting]
    ));
    for Id in ["write", "ask"] {
        while Chat.Model().Pending().next().is_none() {
            Chat.Apply(Events.Next().await.unwrap()).unwrap();
        }
        let Shown = Chat.Model().Pending().next().unwrap().clone();
        assert_eq!(Shown.Id, Id);
        let Answers = Dialogue::Of(&Shown)
            .unwrap()
            .map(|mut Dialog| Dialog.Type('1').unwrap());
        Client
            .Request(Chat.Answer(&Shown, "Approve", None, Answers).unwrap())
            .await
            .unwrap();
        loop {
            let Changes = Chat.Apply(Events.Next().await.unwrap()).unwrap();
            if let [
                Notice::Decision {
                    Id: Recorded,
                    Status,
                },
            ] = Changes.as_slice()
            {
                assert_eq!(Recorded, Id);
                assert_eq!(Status, "Approved");
                break;
            }
        }
        assert!(Chat.Answer(&Shown, "Deny", None, None).is_err());
    }
    let Input = Chat
        .Queue("next".into(), InputPriority::Next, Some(true))
        .unwrap();
    let Journal = InputSubmission::Open(&Dir.path().join("inputs"), "host", "s").unwrap();
    Prepared::New(Journal, Some(Input.clone()), None)
        .unwrap()
        .Send(Client)
        .await
        .unwrap();
    let Receipt = Client.Request(Chat.Withdraw("q".into())).await.unwrap();
    assert_eq!(Withdrawn(&Receipt, "s", "q").unwrap(), Input);
    while Chat.Cursor() < 7 {
        Chat.Apply(Events.Next().await.unwrap()).unwrap();
    }
    assert_eq!(Chat.Model().Runs[0].State, RunState::Completed);
    assert_eq!(
        Chat.Model().Messages[0].Blocks[0].Text.as_deref(),
        Some("done")
    );
    assert!(Chat.Switch(Client, "bad").await.is_err());
    assert_eq!(Chat.Cursor(), 7);
    Chat.Switch(Client, "other").await.unwrap();
    assert_eq!(Chat.SessionId(), "other");
    assert!(Chat.Model().Runs.is_empty());
    assert!(Chat.Model().Messages.is_empty());
    assert!(
        Chat.Apply(Update::Event(
            serde_json::from_value(Event(1, "Approval.Requested", View("ask"))).unwrap()
        ))
        .is_err()
    );
}
#[test]
fn RemoteDecisionOnReload() {
    let mut Chat = Conversation::FromSnapshot(Snapshot("s"), "s").unwrap().0;
    let Apply = |Payload| {
        Update::Event(serde_json::from_value(Event(1, "Approval.Requested", Payload)).unwrap())
    };
    let mut Wrong = View("ask");
    Wrong["SessionId"] = json!("wrong");
    assert!(Chat.Apply(Apply(Wrong)).is_err());
    assert_eq!(Chat.Cursor(), 0);
    Chat.Apply(Apply(View("ask"))).unwrap();
    let Shown = Chat.Model().Pending().next().unwrap().clone();
    let mut Reload = Snapshot("s");
    Reload["Cursor"] = json!("2");
    Reload["Session"]["Cursor"] = json!("2");
    Reload["Approvals"] = json!([Recorded("ask")]);
    let Notices = Chat.Apply(Update::Snapshot(Reload)).unwrap();
    assert!(
        matches!(Notices.as_slice(),[Notice::Resynchronized,Notice::Decision{Id,Status}] if Id=="ask" && Status=="Approved")
    );
    assert!(Chat.Model().Pending().next().is_none());
    assert!(Chat.Answer(&Shown, "Approve", None, None).is_err());
}

#[test]
fn QueueAndToolEventsRespectTheSessionCursor() {
    let mut Chat = Conversation::FromSnapshot(Snapshot("s"), "s").unwrap().0;
    let Item = json!({"Id":"q","SessionId":"s","State":"Pending","Request":{"Input":"hello","Priority":"Next"},"CreatedAt":Time});
    Chat.ReplaceInputs(&json!({"Pending":[Item],"Recent":[]}))
        .unwrap();
    assert_eq!(Chat.Model().Inputs.as_ref().unwrap().Pending[0].Id, "q");
    let Change =
        |N, Kind, Payload| Update::Event(serde_json::from_value(Event(N, Kind, Payload)).unwrap());
    let Call = json!({"Call":{"Id":"x","Name":"Read","Arguments":{}}});
    assert!(Chat.Apply(Change(2, "Tool.Intent", Call.clone())).is_err());
    assert!(Chat.Model().Tools.is_empty());
    Chat.Apply(Change(1, "Tool.Intent", Call)).unwrap();
    assert_eq!(Chat.Model().Tools.len(), 1);
    Chat.Apply(Change(
        1,
        "Extension.Input.State",
        json!({"InputId":"q","State":"Withdrawn"}),
    ))
    .unwrap();
    assert!(Chat.Model().Inputs.is_some());
    Chat.Apply(Change(
        2,
        "Extension.Input.State",
        json!({"InputId":"q","State":"Withdrawn"}),
    ))
    .unwrap();
    assert!(Chat.Model().Inputs.is_none());
    Chat.Apply(Change(
        3,
        "Tool.Result",
        json!({"CallId":"x","Name":"Read","Content":{},"IsError":false,"Artifacts":[]}),
    ))
    .unwrap();
    assert!(Chat.Model().Tools.is_empty());
}

#[test]
fn QuestionsKeepSelectionsAndFreeTextInOrder() {
    let mut Input = View("ask");
    Input["Call"]["Arguments"]["Questions"] = json!([
        {"Question":"Pick any","MultiSelect":true,"Options":[{"Label":"A"},{"Label":"B"},{"Label":"C"}]},
        {"Question":"Why?","Options":[]}
    ]);
    let Shown = serde_json::from_value(Input).unwrap();
    let mut Dialog = Dialogue::Of(&Shown).unwrap().unwrap();
    assert!(Dialog.Confirm().is_none());
    for Key in ['3', '1', '2', '2'] {
        assert!(Dialog.Type(Key).is_none());
    }
    assert!(Dialog.Confirm().is_none());
    Dialog.Text = " Done ".into();
    assert_eq!(Dialog.Confirm().unwrap(), ["A, C", "Done"]);
}

#[test]
fn SlashModesAndInstructionsKeepTheLastRevision() {
    use ArmillaryClientOrchestration::Slash::{Op, Parse};
    use ArmillaryProtocol::{ApprovalMode, SessionSettingsUpdate};
    let mut Update: SessionSettingsUpdate = serde_json::from_value(json!({
        "ExpectedRevision":7,"InstructionsMode":"Replace","Instructions":"keep","Controls":{}
    }))
    .unwrap();
    let Text = "/instructions Append";
    let Op::Instructions(Some(Edit)) =
        Parse(Text, &["/instructions", "Append"], None, None).unwrap()
    else {
        panic!()
    };
    Edit.Apply(&mut Update);
    assert_eq!(Update.Instructions.as_deref(), Some("keep"));
    assert_eq!(Update.InstructionsMode, "Append");
    assert_eq!(Update.ExpectedRevision, 7);
    assert!(matches!(
        Parse("/plan", &["/plan"], None, None).unwrap(),
        Op::Approve(Some(ApprovalMode::Plan))
    ));
}
