use ArmillaryCli::{
    Locale,
    Ports::ClientPort,
    Research::{self, Action, View, ViewKind},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::Mutex,
};
fn Fixture(Kind: &str) -> Value {
    let Items: Value = serde_json::from_str(include_str!(
        "../../vendor/armillaryProtocolRust/fixtures.json"
    ))
    .unwrap();
    Items
        .as_array()
        .unwrap()
        .iter()
        .find(|Item| Item["Valid"] == true && Item["Type"] == Kind)
        .unwrap()["Value"]
        .clone()
}
#[test]
fn ResearchCommandsKeepVersionsQuotesAndCurrentSessionInAllLanguages() {
    for Language in ["en", "zh-Hans", "la"] {
        let Locale = Locale::New(Language);
        let mut Cli = Research::Cli(&Locale);
        assert!(
            Cli.render_long_help()
                .to_string()
                .contains(&Locale.T(ArmillaryCli::Messages::Message::ResearchHelp))
        );
        let Action = Research::TerminalAction(
            "/config Publish SearchRecipes --File 'settings with spaces.json'",
            Some("s"),
            &Locale,
        )
        .unwrap()
        .unwrap();
        assert!(
            matches!(Action,Action::PublishConfig{File,..} if File=="settings with spaces.json")
        );
        assert!(
            matches!(Research::TerminalAction("/research Inspect . Page",Some("s"),&Locale).unwrap(),Some(Action::Inspect{Session,Id}) if Session=="s"&&Id=="Page")
        );
        assert!(Research::TerminalAction("/research Inspect . Page", None, &Locale).is_err());
        assert!(
            Research::TerminalAction(
                "/config Publish SearchRecipes --File 'broken",
                None,
                &Locale
            )
            .is_err()
        );
        assert!(
            Cli.try_get_matches_from(["Research", "Get", "SearchRecipes", "X", "--Revision", "0"])
                .is_err()
        );
    }
}
#[test]
fn EvidenceRequiresSessionOwnershipAndTerminalPresentationKeepsTextInert() {
    let mut Value = Fixture("ResearchPageEvidence");
    let Session = Value["SessionId"].as_str().unwrap().to_string();
    Value["Text"]["Text"] =
        json!("Original 星月\u{1b}]52;c;YXR0YWNr\u{7}\n<script>not executed</script>");
    let Source = Research::Evidence(&serde_json::to_vec(&Value).unwrap(), &Session).unwrap();
    for Language in ["en", "zh-Hans", "la"] {
        let Locale = Locale::New(Language);
        let Output = Research::Format(
            &View {
                Kind: ViewKind::Evidence,
                Value: Source.clone(),
            },
            &Locale,
        )
        .unwrap();
        assert!(
            Output.contains("Original 星月") && Output.contains("<script>not executed</script>")
        );
        assert!(!Output.contains('\u{1b}') && !Output.contains('\u{7}'));
        assert!(Output.contains(&Locale.T(ArmillaryCli::Messages::Message::ResearchStoredNote)));
        let Definition = |Name: &str, DisplayKey: &str| json!({"Name":Name,"Description":"","InputSchema":{},"OutputSchema":{},"SideEffect":"Reconcile","ImplementationDigest":"a".repeat(64),"Attributes":{"DisplayKey":DisplayKey,"Approval":{"Kind":"Never"},"Scope":"Both","Capture":false,"SelfRecorded":true}});
        let Tools = ArmillaryCli::Tools::ToolCatalog::Parse(&json!([
            Definition("Fetcher", "Research.Fetch"),
            Definition("WebFetch", "worker"),
        ]))
        .unwrap();
        let Result = |Name: &str| json!({"Name":Name,"IsError":true,"Content":{"Stage":"NotSent","Error":{"Code":"Research.Scope"}}});
        let Progress = Research::Progress("Tool.Result", &Result("Fetcher"), &Locale, &Tools)
            .unwrap()
            .unwrap();
        assert!(Progress.contains("NotSent") && Progress.contains("Research.Scope"));
        // The display key of the definition decides, not the tool name.
        assert!(
            Research::Progress("Tool.Result", &Result("WebFetch"), &Locale, &Tools)
                .unwrap()
                .is_none()
        );
    }
    assert!(Research::Evidence(&serde_json::to_vec(&Value).unwrap(), "Other").is_err());
    Value["Raw"]["Owner"]["Id"] = json!("foreign");
    assert!(Research::Evidence(&serde_json::to_vec(&Value).unwrap(), &Session).is_err());
}
#[derive(Default)]
struct Mock {
    Configs: BTreeMap<String, Value>,
    Requests: Vec<Value>,
    Posts: usize,
    Lose: bool,
}
async fn Server(State: Arc<Mutex<Mock>>) -> (String, tokio::task::JoinHandle<()>) {
    let Listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let Url = format!("http://{}", Listener.local_addr().unwrap());
    let Task = tokio::spawn(async move {
        loop {
            let (mut Stream, _) = Listener.accept().await.unwrap();
            let State = State.clone();
            tokio::spawn(async move {
                let mut Bytes = Vec::new();
                let (End, Len) = loop {
                    let mut Buffer = [0; 4096];
                    let Count = Stream.read(&mut Buffer).await.unwrap();
                    if Count == 0 {
                        return;
                    }
                    Bytes.extend_from_slice(&Buffer[..Count]);
                    if let Some(End) = Bytes.windows(4).position(|Window| Window == b"\r\n\r\n") {
                        let Headers = String::from_utf8_lossy(&Bytes[..End]).to_lowercase();
                        let Len = Headers
                            .lines()
                            .find_map(|Line| Line.strip_prefix("content-length:"))
                            .map(|Value| Value.trim().parse::<usize>().unwrap())
                            .unwrap_or(0);
                        break (End + 4, Len);
                    }
                };
                while Bytes.len() < End + Len {
                    let mut Buffer = [0; 4096];
                    let Count = Stream.read(&mut Buffer).await.unwrap();
                    if Count == 0 {
                        return;
                    }
                    Bytes.extend_from_slice(&Buffer[..Count]);
                }
                let Headers = String::from_utf8_lossy(&Bytes[..End]);
                let mut Parts = Headers.lines().next().unwrap().split_whitespace();
                let Method = Parts.next().unwrap();
                let Path = Parts.next().unwrap();
                let Input: Value = if Len == 0 {
                    Value::Null
                } else {
                    serde_json::from_slice(&Bytes[End..End + Len]).unwrap()
                };
                let mut Guard = State.lock().await;
                let (Status, Value) = if Path == "/Api/V3/Meta" {
                    (
                        200,
                        json!({"ServerInstanceId":"Host","SupportedProtocols":["3.0"],"Features":["ResearchProviders","ResearchCollection"],"Limits":{}}),
                    )
                } else if Method == "POST" {
                    Guard.Posts += 1;
                    Guard.Requests.push(Input.clone());
                    let Value = if Path == "/Api/V3/Research/Collect" {
                        json!({"OperationId":Input["OperationId"],"SessionId":Input["SessionId"],"EvidenceArtifactId":Input["EvidenceArtifactId"],"Source":{"Space":{"Authority":"Host","SpaceId":"archive"},"SourceId":"page","Revision":1,"Epoch":1,"Digest":"0".repeat(64)}})
                    } else {
                        let Key = format!(
                            "{}/{}/{}",
                            Path,
                            Input["Id"].as_str().unwrap(),
                            Input["Revision"]
                        );
                        Guard.Configs.insert(Key, Input.clone());
                        Input
                    };
                    if Guard.Lose {
                        Guard.Lose = false;
                        return;
                    }
                    (200, Value)
                } else if let Some(Config) = Guard.Configs.get(Path) {
                    (200, Config.clone())
                } else {
                    (
                        404,
                        json!({"Error":{"Code":"Config.Missing","Class":"NotFound","Message":"Absent","Params":{},"RequestId":"Request","Retryable":false}}),
                    )
                };
                drop(Guard);
                let Body = Value.to_string();
                let Reason = if Status == 200 { "OK" } else { "Not Found" };
                let _=Stream.write_all(format!("HTTP/1.1 {Status} {Reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{Body}",Body.len()).as_bytes()).await;
            });
        }
    });
    (Url, Task)
}
#[tokio::test]
async fn ResearchPublicationRecoversAckWithoutRepublishingAndCollectionReusesItsKey() {
    let Root = tempfile::tempdir().unwrap();
    let Token = Root.path().join("token");
    ArmillaryCli::Durable::ReplaceFile(&Token, b"Fixture").unwrap();
    let State = Arc::new(Mutex::new(Mock {
        Lose: true,
        ..Default::default()
    }));
    let (Url, Server) = Server(State.clone()).await;
    let Client = ClientPort::ConnectRemote(&Url, &Token).await.unwrap();
    let Directory = Root.path().join("state");
    let Body = Fixture("WebSearchRecipe");
    let File = Root.path().join("recipe.json");
    std::fs::write(&File, serde_json::to_vec(&Body).unwrap()).unwrap();
    let Publication = Action::PublishConfig {
        Kind: "SearchRecipes".into(),
        File: File.to_str().unwrap().into(),
    };
    assert!(
        Research::ExecuteIn(&Client, Publication, "Host", &Directory)
            .await
            .is_err()
    );
    let Pending = Research::ExecuteIn(&Client, Action::PendingPublish, "Host", &Directory)
        .await
        .unwrap();
    assert_eq!(Pending.Value["Request"]["Body"], Body);
    let Reopened = ClientPort::ConnectRemote(&Url, &Token).await.unwrap();
    let Confirmed = Research::ExecuteIn(&Reopened, Action::RetryPublish, "Host", &Directory)
        .await
        .unwrap();
    assert_eq!(Confirmed.Value, Body);
    assert_eq!(State.lock().await.Posts, 1);
    assert!(
        Research::ExecuteIn(&Client, Action::PendingPublish, "Host", &Directory)
            .await
            .unwrap()
            .Value
            .is_null()
    );
    let mut ChangedBody = Body.clone();
    ChangedBody["MaxResults"] = json!(99);
    std::fs::write(&File, serde_json::to_vec(&ChangedBody).unwrap()).unwrap();
    let Conflict = Research::ExecuteIn(
        &Client,
        Action::PublishConfig {
            Kind: "SearchRecipes".into(),
            File: File.to_str().unwrap().into(),
        },
        "Host",
        &Directory,
    )
    .await
    .unwrap_err();
    assert_eq!(Conflict.Code, "Config.RevisionConflict");
    assert!(
        Research::ExecuteIn(&Client, Action::PendingPublish, "Host", &Directory)
            .await
            .unwrap()
            .Value
            .is_null()
    );
    assert_eq!(State.lock().await.Posts, 1);
    State.lock().await.Lose = true;
    let Selected = Action::Collect {
        Session: "s".into(),
        Evidence: "Page".into(),
        Archive: "Archive".into(),
        Revision: 1,
    };
    assert!(
        Research::ExecuteIn(&Client, Selected.clone(), "Host", &Directory)
            .await
            .is_err()
    );
    assert!(
        Research::ExecuteIn(
            &Client,
            Action::Pending("s".into()),
            "other-host",
            &Directory
        )
        .await
        .unwrap()
        .Value
        .is_null()
    );
    let Changed = Action::Collect {
        Session: "s".into(),
        Evidence: "Other".into(),
        Archive: "Archive".into(),
        Revision: 1,
    };
    assert_eq!(
        Research::ExecuteIn(&Client, Changed, "Host", &Directory)
            .await
            .unwrap_err()
            .Code,
        "Submission.Pending"
    );
    let Value = Research::ExecuteIn(&Reopened, Action::Retry("s".into()), "Host", &Directory)
        .await
        .unwrap();
    assert_eq!(Value.Value["EvidenceArtifactId"], "Page");
    let Guard = State.lock().await;
    assert_eq!(Guard.Posts, 3);
    assert_eq!(Guard.Requests[1], Guard.Requests[2]);
    Server.abort();
}
