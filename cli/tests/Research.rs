#[cfg(feature = "embedded")]
#[tokio::test]
async fn EmbeddedResearchCatalogUsesTheSameTypedHostContract() {
    use ArmillaryCli::Ports::{ClientPort, Command, HostCommand};
    let Root = tempfile::tempdir().unwrap();
    let Host = ArmillaryHost::Host::Open(
        serde_json::from_value(serde_json::json!({"DataDir":Root.path().join("data")})).unwrap(),
        ArmillaryHost::HostExtensions::default(),
    )
    .await
    .unwrap();
    let Port = ClientPort::Embedded(Host.clone());
    let Value = Port
        .Request(Command::Host(HostCommand::ResearchCapabilities))
        .await
        .unwrap();
    assert_eq!(Value, serde_json::json!(Host.ResearchCapabilities()));
    assert_eq!(Value["SessionToolsAvailable"], false);
    assert_eq!(Value["EgressRefs"], serde_json::json!([]));
    Port.Shutdown().await;
}

#[test]
fn ResearchPreviewsAndReceiptsArePresentedInThreeLanguages() {
    use ArmillaryCli::{Locale, Messages::Message};
    use serde_json::json;
    let Preview = json!({"Kind":"Research","Digest":"fixed-preview","Research":{"Action":{"Kind":"Search","Request":{"Query":"星月"}},"Scope":{"EgressRef":"proxy"},"Budget":{"MaxRequests":4}}});
    let Receipt = json!({"Kind":"Research","Research":{"Evidence":{"Id":"source","Sha256":"content-digest"},"WireBytes":100,"DecodedBytes":200}});
    for Language in ["en", "zh-Hans", "la"] {
        let Locale = Locale::New(Language);
        let Text = ArmillaryCli::Effects::Preview(&Preview, &Locale)
            .unwrap()
            .unwrap();
        assert!(Text.contains(&Locale.T(Message::ResearchPreview)));
        assert!(Text.contains("星月") && Text.contains("Proxy"));
        let Text = ArmillaryCli::Effects::Receipt(&Receipt, &Locale)
            .unwrap()
            .unwrap();
        assert!(Text.contains(&Locale.T(Message::ResearchReceipt)));
        assert!(Text.contains("content-digest") && Text.contains("200"));
    }
}

#[tokio::test]
async fn RemoteCollectionUsesItsContractAndRejectsForeignOrUnadvertisedReceipts() {
    use ArmillaryCli::{
        Ports::{ClientPort, Command, HostCommand},
        Transport::Client,
    };
    use serde_json::{Value, json};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    for Mode in ["Accepted", "Foreign", "wrong-operation", "Unsupported"] {
        let Root = tempfile::tempdir().unwrap();
        let Token = Root.path().join("token");
        ArmillaryCli::Durable::ReplaceFile(&Token, b"test-token").unwrap();
        let Input = json!({"OperationId":"Once","SessionId":"s","EvidenceArtifactId":"evidence","Archive":{"Id":"archive","Revision":1}});
        let Expected = Input.clone();
        let Calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let Counter = Calls.clone();
        let Listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let Base = format!("http://{}", Listener.local_addr().unwrap());
        let Server = tokio::spawn(async move {
            loop {
                let (mut Stream, _) = Listener.accept().await.unwrap();
                let mut Bytes = Vec::new();
                let (End, Len) = loop {
                    let mut Buffer = [0; 4096];
                    let Count = Stream.read(&mut Buffer).await.unwrap();
                    assert!(Count > 0);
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
                    assert!(Count > 0);
                    Bytes.extend_from_slice(&Buffer[..Count]);
                }
                let Headers = String::from_utf8_lossy(&Bytes[..End]).to_lowercase();
                assert!(
                    Headers.contains("authorization: bearer test-token")
                        && Headers.contains("armillary-protocol: 2.0")
                );
                let Value = if Headers.starts_with("get /Api/V3/Meta ") {
                    json!({"ServerInstanceId":"Host","SupportedProtocols":["2.0"],"Features":if Mode=="Unsupported"{json!([])}else{json!(["researchCollection"])},"Limits":{}})
                } else {
                    assert!(Headers.starts_with("post /Api/V3/Research/Collect "));
                    Counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    assert_eq!(
                        serde_json::from_slice::<Value>(&Bytes[End..End + Len]).unwrap(),
                        Expected
                    );
                    json!({"OperationId":if Mode=="wrong-operation"{"other"}else{"Once"},"SessionId":"s","EvidenceArtifactId":"evidence","Source":{"Space":{"Authority":if Mode=="foreign"{"other"}else{"Host"},"SpaceId":"archive"},"SourceId":"page","Revision":1,"Epoch":1,"Digest":"0".repeat(64)}})
                };
                let Body = Value.to_string();
                Stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{Body}",Body.len()).as_bytes()).await.unwrap();
            }
        });
        let Port = ClientPort::Remote(Client::New(&Base, &Token).await.unwrap());
        let Result = Port
            .Request(Command::Host(HostCommand::CollectResearchPage(
                serde_json::from_value(Input).unwrap(),
            )))
            .await;
        if Mode == "Accepted" {
            assert_eq!(Result.unwrap()["Source"]["SourceId"], "Page");
        } else {
            assert_eq!(
                Result.unwrap_err().Code,
                if Mode == "Unsupported" {
                    "Research.Unsupported"
                } else {
                    "Research.ReceiptMismatch"
                }
            );
        }
        assert_eq!(
            Calls.load(std::sync::atomic::Ordering::SeqCst),
            usize::from(Mode != "Unsupported")
        );
        Server.abort();
    }
}
