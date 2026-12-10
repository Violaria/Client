use armillaryCli::{
    Locale,
    ports::ClientPort,
    research::{self, Action, View, ViewKind},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::Mutex,
};
fn fixture(kind: &str) -> Value {
    let items: Value = serde_json::from_str(include_str!(
        "../../vendor/armillaryProtocolRust/fixtures.json"
    ))
    .unwrap();
    items
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["valid"] == true && item["type"] == kind)
        .unwrap()["value"]
        .clone()
}
#[test]
fn researchCommandsKeepVersionsQuotesAndCurrentSessionInAllLanguages() {
    for language in ["en", "zh-Hans", "la"] {
        let locale = Locale::new(language);
        let mut cli = research::cli(&locale);
        assert!(
            cli.render_long_help()
                .to_string()
                .contains(&locale.t(armillaryCli::messages::Message::ResearchHelp))
        );
        let action = research::terminalAction(
            "/config publish searchRecipes --file 'settings with spaces.json'",
            Some("s"),
            &locale,
        )
        .unwrap()
        .unwrap();
        assert!(
            matches!(action,Action::PublishConfig{file,..} if file=="settings with spaces.json")
        );
        assert!(
            matches!(research::terminalAction("/research inspect . page",Some("s"),&locale).unwrap(),Some(Action::Inspect{session,id}) if session=="s"&&id=="page")
        );
        assert!(research::terminalAction("/research inspect . page", None, &locale).is_err());
        assert!(
            research::terminalAction(
                "/config publish searchRecipes --file 'broken",
                None,
                &locale
            )
            .is_err()
        );
        assert!(
            cli.try_get_matches_from(["research", "get", "searchRecipes", "x", "--revision", "0"])
                .is_err()
        );
    }
}
#[test]
fn evidenceRequiresSessionOwnershipAndTerminalPresentationKeepsTextInert() {
    let mut value = fixture("ResearchPageEvidence");
    let session = value["sessionId"].as_str().unwrap().to_string();
    value["text"]["text"] =
        json!("Original 星月\u{1b}]52;c;YXR0YWNr\u{7}\n<script>not executed</script>");
    let source = research::evidence(&serde_json::to_vec(&value).unwrap(), &session).unwrap();
    for language in ["en", "zh-Hans", "la"] {
        let locale = Locale::new(language);
        let output = research::format(
            &View {
                kind: ViewKind::Evidence,
                value: source.clone(),
            },
            &locale,
        )
        .unwrap();
        assert!(
            output.contains("Original 星月") && output.contains("<script>not executed</script>")
        );
        assert!(!output.contains('\u{1b}') && !output.contains('\u{7}'));
        assert!(output.contains(&locale.t(armillaryCli::messages::Message::ResearchStoredNote)));
        let definition = |name: &str, displayKey: &str| json!({"name":name,"description":"","inputSchema":{},"outputSchema":{},"sideEffect":"reconcile","implementationDigest":"a".repeat(64),"attributes":{"displayKey":displayKey,"approval":{"kind":"never"},"scope":"both","capture":false,"selfRecorded":true}});
        let tools = armillaryCli::tools::ToolCatalog::parse(&json!([
            definition("Fetcher", "research.fetch"),
            definition("WebFetch", "worker"),
        ]))
        .unwrap();
        let result = |name: &str| json!({"name":name,"isError":true,"content":{"stage":"notSent","error":{"code":"research.scope"}}});
        let progress = research::progress("tool.result", &result("Fetcher"), &locale, &tools)
            .unwrap()
            .unwrap();
        assert!(progress.contains("notSent") && progress.contains("research.scope"));
        // The display key of the definition decides, not the tool name.
        assert!(
            research::progress("tool.result", &result("WebFetch"), &locale, &tools)
                .unwrap()
                .is_none()
        );
    }
    assert!(research::evidence(&serde_json::to_vec(&value).unwrap(), "other").is_err());
    value["raw"]["owner"]["id"] = json!("foreign");
    assert!(research::evidence(&serde_json::to_vec(&value).unwrap(), &session).is_err());
}
#[derive(Default)]
struct Mock {
    configs: BTreeMap<String, Value>,
    requests: Vec<Value>,
    posts: usize,
    lose: bool,
}
async fn server(state: Arc<Mutex<Mock>>) -> (String, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            let state = state.clone();
            tokio::spawn(async move {
                let mut bytes = Vec::new();
                let (end, len) = loop {
                    let mut buffer = [0; 4096];
                    let count = stream.read(&mut buffer).await.unwrap();
                    if count == 0 {
                        return;
                    }
                    bytes.extend_from_slice(&buffer[..count]);
                    if let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
                        let headers = String::from_utf8_lossy(&bytes[..end]).to_lowercase();
                        let len = headers
                            .lines()
                            .find_map(|line| line.strip_prefix("content-length:"))
                            .map(|value| value.trim().parse::<usize>().unwrap())
                            .unwrap_or(0);
                        break (end + 4, len);
                    }
                };
                while bytes.len() < end + len {
                    let mut buffer = [0; 4096];
                    let count = stream.read(&mut buffer).await.unwrap();
                    if count == 0 {
                        return;
                    }
                    bytes.extend_from_slice(&buffer[..count]);
                }
                let headers = String::from_utf8_lossy(&bytes[..end]);
                let mut parts = headers.lines().next().unwrap().split_whitespace();
                let method = parts.next().unwrap();
                let path = parts.next().unwrap();
                let input: Value = if len == 0 {
                    Value::Null
                } else {
                    serde_json::from_slice(&bytes[end..end + len]).unwrap()
                };
                let mut guard = state.lock().await;
                let (status, value) = if path == "/api/v2/meta" {
                    (
                        200,
                        json!({"serverInstanceId":"host","supportedProtocols":["2.0"],"features":["researchProviders","researchCollection"],"limits":{}}),
                    )
                } else if method == "POST" {
                    guard.posts += 1;
                    guard.requests.push(input.clone());
                    let value = if path == "/api/v2/research/collect" {
                        json!({"operationId":input["operationId"],"sessionId":input["sessionId"],"evidenceArtifactId":input["evidenceArtifactId"],"source":{"space":{"authority":"host","spaceId":"archive"},"sourceId":"page","revision":1,"epoch":1,"digest":"0".repeat(64)}})
                    } else {
                        let key = format!(
                            "{}/{}/{}",
                            path,
                            input["id"].as_str().unwrap(),
                            input["revision"]
                        );
                        guard.configs.insert(key, input.clone());
                        input
                    };
                    if guard.lose {
                        guard.lose = false;
                        return;
                    }
                    (200, value)
                } else if let Some(config) = guard.configs.get(path) {
                    (200, config.clone())
                } else {
                    (
                        404,
                        json!({"error":{"code":"config.missing","class":"notFound","message":"Absent","params":{},"requestId":"request","retryable":false}}),
                    )
                };
                drop(guard);
                let body = value.to_string();
                let reason = if status == 200 { "OK" } else { "Not Found" };
                let _=stream.write_all(format!("HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await;
            });
        }
    });
    (url, task)
}
#[tokio::test]
async fn researchPublicationRecoversAckWithoutRepublishingAndCollectionReusesItsKey() {
    let root = tempfile::tempdir().unwrap();
    let token = root.path().join("token");
    std::fs::write(&token, "fixture").unwrap();
    std::fs::set_permissions(&token, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
    let state = Arc::new(Mutex::new(Mock {
        lose: true,
        ..Default::default()
    }));
    let (url, server) = server(state.clone()).await;
    let client = ClientPort::remote(&url, &token).await.unwrap();
    let directory = root.path().join("state");
    let body = fixture("WebSearchRecipe");
    let file = root.path().join("recipe.json");
    std::fs::write(&file, serde_json::to_vec(&body).unwrap()).unwrap();
    let publication = Action::PublishConfig {
        kind: "searchRecipes".into(),
        file: file.to_str().unwrap().into(),
    };
    assert!(
        research::executeIn(&client, publication, "host", &directory)
            .await
            .is_err()
    );
    let pending = research::executeIn(&client, Action::PendingPublish, "host", &directory)
        .await
        .unwrap();
    assert_eq!(pending.value["request"]["body"], body);
    let reopened = ClientPort::remote(&url, &token).await.unwrap();
    let confirmed = research::executeIn(&reopened, Action::RetryPublish, "host", &directory)
        .await
        .unwrap();
    assert_eq!(confirmed.value, body);
    assert_eq!(state.lock().await.posts, 1);
    assert!(
        research::executeIn(&client, Action::PendingPublish, "host", &directory)
            .await
            .unwrap()
            .value
            .is_null()
    );
    let mut changedBody = body.clone();
    changedBody["maxResults"] = json!(99);
    std::fs::write(&file, serde_json::to_vec(&changedBody).unwrap()).unwrap();
    let conflict = research::executeIn(
        &client,
        Action::PublishConfig {
            kind: "searchRecipes".into(),
            file: file.to_str().unwrap().into(),
        },
        "host",
        &directory,
    )
    .await
    .unwrap_err();
    assert_eq!(conflict.code, "config.revisionConflict");
    assert!(
        research::executeIn(&client, Action::PendingPublish, "host", &directory)
            .await
            .unwrap()
            .value
            .is_null()
    );
    assert_eq!(state.lock().await.posts, 1);
    state.lock().await.lose = true;
    let selected = Action::Collect {
        session: "s".into(),
        evidence: "page".into(),
        archive: "archive".into(),
        revision: 1,
    };
    assert!(
        research::executeIn(&client, selected.clone(), "host", &directory)
            .await
            .is_err()
    );
    assert!(
        research::executeIn(
            &client,
            Action::Pending("s".into()),
            "other-host",
            &directory
        )
        .await
        .unwrap()
        .value
        .is_null()
    );
    let changed = Action::Collect {
        session: "s".into(),
        evidence: "other".into(),
        archive: "archive".into(),
        revision: 1,
    };
    assert_eq!(
        research::executeIn(&client, changed, "host", &directory)
            .await
            .unwrap_err()
            .code,
        "submission.pending"
    );
    let value = research::executeIn(&reopened, Action::Retry("s".into()), "host", &directory)
        .await
        .unwrap();
    assert_eq!(value.value["evidenceArtifactId"], "page");
    let guard = state.lock().await;
    assert_eq!(guard.posts, 3);
    assert_eq!(guard.requests[1], guard.requests[2]);
    server.abort();
}
#[cfg(feature = "embedded")]
#[tokio::test]
async fn embeddedControlsPublishAndReadNativeSearchConfigurationWithoutNetwork() {
    let root = tempfile::tempdir().unwrap();
    let host=armillaryHost::Host::open(serde_json::from_value(json!({"dataDir":root.path().join("data"),"workspaces":{"work":root.path()},"researchEgress":{"lan":{"mode":"direct"}}})).unwrap(), armillaryHost::HostExtensions::default()).await.unwrap();
    let client = ClientPort::Embedded(host.clone());
    let defs = [
        (
            "researchScopes",
            json!({"id":"local","revision":1,"publicWeb":false,"allowedOrigins":["http://127.0.0.1:9999"],"allowedPorts":[9999],"egressRef":"lan","maxRedirects":2,"timeoutMs":1000,"maxWireBytes":4096,"maxDecodedBytes":8192,"maxTextBytes":4096}),
        ),
        (
            "searchInstances",
            json!({"id":"engine","revision":1,"provider":"searxng","endpoint":"http://127.0.0.1:9999/search","scope":{"id":"local","revision":1},"maxConcurrency":2}),
        ),
        (
            "searchRecipes",
            json!({"id":"native","revision":1,"instance":{"id":"engine","revision":1},"nativeParameters":{"query":{"language":"la","engines":"wikipedia","pageno":2}},"allowedOverrides":["/query/pageno"],"allowedDomains":[],"blockedDomains":[],"maxResults":10}),
        ),
    ];
    for (kind, body) in defs {
        let file = root.path().join(format!("{kind}.json"));
        std::fs::write(&file, serde_json::to_vec(&body).unwrap()).unwrap();
        let view = research::executeIn(
            &client,
            Action::PublishConfig {
                kind: kind.into(),
                file: file.to_str().unwrap().into(),
            },
            "host",
            &root.path().join("state"),
        )
        .await
        .unwrap();
        assert_eq!(view.value, body);
        let read = research::executeIn(
            &client,
            Action::ReadConfig {
                kind: kind.into(),
                id: body["id"].as_str().unwrap().into(),
                revision: Some(1),
            },
            "host",
            &root.path().join("state"),
        )
        .await
        .unwrap();
        assert_eq!(read.value, body);
    }
    assert!(
        host.sessions(&armillaryHost::Caller::LocalOwner)
            .await
            .unwrap()
            .is_empty()
    );
    client.shutdown().await;
}
