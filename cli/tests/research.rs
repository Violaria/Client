#[cfg(feature = "embedded")]
#[tokio::test]
async fn embeddedResearchCatalogUsesTheSameTypedHostContract() {
    use armillaryCli::ports::{ClientPort, Command, HostCommand};
    let root = tempfile::tempdir().unwrap();
    let host = armillaryHost::Host::open(
        serde_json::from_value(serde_json::json!({"dataDir":root.path().join("data")})).unwrap(),
        armillaryHost::HostExtensions::default(),
    )
    .await
    .unwrap();
    let port = ClientPort::Embedded(host.clone());
    let value = port
        .request(Command::Host(HostCommand::ResearchCapabilities))
        .await
        .unwrap();
    assert_eq!(value, serde_json::json!(host.researchCapabilities()));
    assert_eq!(value["sessionToolsAvailable"], false);
    assert_eq!(value["egressRefs"], serde_json::json!([]));
    port.shutdown().await;
}

#[test]
fn researchPreviewsAndReceiptsArePresentedInThreeLanguages() {
    use armillaryCli::{Locale, messages::Message};
    use serde_json::json;
    let preview = json!({"kind":"research","digest":"fixed-preview","research":{"action":{"kind":"search","request":{"query":"星月"}},"scope":{"egressRef":"proxy"},"budget":{"maxRequests":4}}});
    let receipt = json!({"kind":"research","research":{"evidence":{"id":"source","sha256":"content-digest"},"wireBytes":100,"decodedBytes":200}});
    for language in ["en", "zh-Hans", "la"] {
        let locale = Locale::new(language);
        let text = armillaryCli::effects::preview(&preview, &locale)
            .unwrap()
            .unwrap();
        assert!(text.contains(&locale.t(Message::ResearchPreview)));
        assert!(text.contains("星月") && text.contains("proxy"));
        let text = armillaryCli::effects::receipt(&receipt, &locale)
            .unwrap()
            .unwrap();
        assert!(text.contains(&locale.t(Message::ResearchReceipt)));
        assert!(text.contains("content-digest") && text.contains("200"));
    }
}

#[tokio::test]
async fn remoteCollectionUsesItsContractAndRejectsForeignOrUnadvertisedReceipts() {
    use armillaryCli::{
        ports::{ClientPort, Command, HostCommand},
        transport::Client,
    };
    use serde_json::{Value, json};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    for mode in ["accepted", "foreign", "wrong-operation", "unsupported"] {
        let root = tempfile::tempdir().unwrap();
        let token = root.path().join("token");
        std::fs::write(&token, "test-token").unwrap();
        std::fs::set_permissions(&token, std::os::unix::fs::PermissionsExt::from_mode(0o600))
            .unwrap();
        let input = json!({"operationId":"once","sessionId":"s","evidenceArtifactId":"evidence","archive":{"id":"archive","revision":1}});
        let expected = input.clone();
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = calls.clone();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut bytes = Vec::new();
                let (end, len) = loop {
                    let mut buffer = [0; 4096];
                    let count = stream.read(&mut buffer).await.unwrap();
                    assert!(count > 0);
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
                    assert!(count > 0);
                    bytes.extend_from_slice(&buffer[..count]);
                }
                let headers = String::from_utf8_lossy(&bytes[..end]).to_lowercase();
                assert!(
                    headers.contains("authorization: bearer test-token")
                        && headers.contains("armillary-protocol: 2.0")
                );
                let value = if headers.starts_with("get /api/v2/meta ") {
                    json!({"serverInstanceId":"host","supportedProtocols":["2.0"],"features":if mode=="unsupported"{json!([])}else{json!(["researchCollection"])},"limits":{}})
                } else {
                    assert!(headers.starts_with("post /api/v2/research/collect "));
                    counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    assert_eq!(
                        serde_json::from_slice::<Value>(&bytes[end..end + len]).unwrap(),
                        expected
                    );
                    json!({"operationId":if mode=="wrong-operation"{"other"}else{"once"},"sessionId":"s","evidenceArtifactId":"evidence","source":{"space":{"authority":if mode=="foreign"{"other"}else{"host"},"spaceId":"archive"},"sourceId":"page","revision":1,"epoch":1,"digest":"0".repeat(64)}})
                };
                let body = value.to_string();
                stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
            }
        });
        let port = ClientPort::Remote(Client::new(&base, &token).await.unwrap());
        let result = port
            .request(Command::Host(HostCommand::CollectResearchPage(
                serde_json::from_value(input).unwrap(),
            )))
            .await;
        if mode == "accepted" {
            assert_eq!(result.unwrap()["source"]["sourceId"], "page");
        } else {
            assert_eq!(
                result.unwrap_err().code,
                if mode == "unsupported" {
                    "research.unsupported"
                } else {
                    "research.receiptMismatch"
                }
            );
        }
        assert_eq!(
            calls.load(std::sync::atomic::Ordering::SeqCst),
            usize::from(mode != "unsupported")
        );
        server.abort();
    }
}
