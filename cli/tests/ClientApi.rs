use ArmillaryCli::Transport::CallDecoder;
use serde_json::json;

#[test]
fn callStreamsAcceptDeltasWithoutIdsAndStatusEventsUnderTheirOwnIds() {
    let call = json!({"id":"call_1","status":"completed","model":{"route":{"id":"pool","revision":1},"candidate":"brain","recipe":{"id":"brain","revision":1},"instance":{"id":"local","revision":1},"providerModel":"fixture"},"createdAt":"2026-11-13T00:00:00Z","updatedAt":"2026-11-13T00:00:01Z"});
    let delta = json!({"sequence":"1","kind":"output.delta","delta":{"block":0,"kind":"text","text":"Hel"}});
    let completed = json!({"sequence":"2","kind":"call.completed","call":call});
    let stream = format!(
        "event: armillary\ndata: {delta}\n\n: keep-alive\n\nevent: armillary\nid: call_1:2\ndata: {completed}\n\n"
    );
    let mut decoder = CallDecoder::new("call_1");
    // A frame split across reads is decoded once it is complete.
    let (first, second) = stream.as_bytes().split_at(20);
    assert!(decoder.push(first).unwrap().is_empty());
    let events = decoder.push(second).unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(
        events[0].delta.as_ref().unwrap().text.as_deref(),
        Some("Hel")
    );
    assert_eq!(events[1].kind, "call.completed");
    // A status event under another call's ID is refused.
    let foreign = format!("event: armillary\nid: call_2:2\ndata: {completed}\n\n");
    assert_eq!(
        CallDecoder::new("call_1")
            .push(foreign.as_bytes())
            .unwrap_err()
            .code,
        "events.id"
    );
    // The Host ends a stream with the fault that ended it.
    let fault = "event: protocol.error\ndata: {\"code\":\"auth.keyRevoked\",\"params\":{}}\n\n";
    assert_eq!(
        CallDecoder::new("call_1")
            .push(fault.as_bytes())
            .unwrap_err()
            .code,
        "auth.keyRevoked"
    );
}

#[cfg(feature = "embedded")]
#[tokio::test]
async fn embeddedHostManagesPrincipalsAndKeysAsItsLocalOwner() {
    use ArmillaryCli::Ports::{ClientApiCommand, ClientPort, Command};
    let root = tempfile::tempdir().unwrap();
    let host = ArmillaryHost::Host::open(
        serde_json::from_value(
            json!({"dataDir":root.path().join("data"),"workspaces":{"work":root.path()}}),
        )
        .unwrap(),
        ArmillaryHost::HostExtensions::default(),
    )
    .await
    .unwrap();
    let port = ClientPort::Embedded(host.clone());
    let catalog = port
        .request(Command::Host(ArmillaryCli::Ports::HostCommand::Drivers))
        .await
        .unwrap();
    let seed: Vec<_> = catalog["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|manifest| manifest["family"] == "seed")
        .collect();
    for (id, capability) in [
        ("Seed", "chat"),
        ("Seed-Images", "image.generate"),
        ("Seed-Video", "video.generate"),
    ] {
        assert!(seed.iter().any(|driver| {
            driver["id"] == id
                && driver["capabilities"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(capability))
        }));
    }
    let request = |command: ClientApiCommand| port.request(Command::ClientApi(Box::new(command)));
    let identity = request(ClientApiCommand::Identity).await.unwrap();
    assert_eq!(identity["credential"]["kind"], "localOwner");
    let access = json!({"scopes":["models:read"],"grants":{"models":{"kind":"ids","ids":["pool"]},"recipes":{"kind":"ids","ids":[]},"workspaces":{"kind":"ids","ids":[]}}});
    let created = request(ClientApiCommand::CreatePrincipal(
        serde_json::from_value(json!({"id":"reader","name":"Reader","access":access})).unwrap(),
    ))
    .await
    .unwrap();
    ArmillaryProtocol::ValidateDocument("PrincipalView", &created).unwrap();
    let issued = request(ClientApiCommand::CreateKey {
        principal: "reader".into(),
        request: serde_json::from_value(json!({"name":"laptop","access":access})).unwrap(),
    })
    .await
    .unwrap();
    ArmillaryProtocol::ValidateDocument("KeyIssued", &issued).unwrap();
    // The issued key authenticates as its principal.
    let (_, authenticated) = host
        .authenticate(issued["secret"].as_str().unwrap())
        .await
        .unwrap();
    assert_eq!(authenticated.principal.id, "reader");
    let keyId = issued["key"]["keyId"].as_str().unwrap().to_owned();
    let keys = request(ClientApiCommand::Keys {
        principal: "reader".into(),
        after: None,
    })
    .await
    .unwrap();
    assert_eq!(keys["items"][0]["keyId"], keyId.as_str());
    let revoked = request(ClientApiCommand::RevokeKey {
        principal: "reader".into(),
        key: keyId,
    })
    .await
    .unwrap();
    assert_eq!(revoked["status"], "revoked");
    assert_eq!(
        host.authenticate(issued["secret"].as_str().unwrap())
            .await
            .unwrap_err()
            .code,
        "auth.keyRevoked"
    );
    // A key cannot carry access its principal lacks.
    let wider = json!({"scopes":["sessions:write"],"grants":access["grants"]});
    assert_eq!(
        request(ClientApiCommand::CreateKey {
            principal: "reader".into(),
            request: serde_json::from_value(json!({"name":"wider","access":wider})).unwrap(),
        })
        .await
        .unwrap_err()
        .code,
        "auth.delegationExceeded"
    );
    let disabled = request(ClientApiCommand::SetStatus {
        principal: "reader".into(),
        status: ArmillaryProtocol::PrincipalStatus::Disabled,
    })
    .await
    .unwrap();
    assert_eq!(disabled["status"], "disabled");
    assert_eq!(
        request(ClientApiCommand::Models { after: None })
            .await
            .unwrap()["items"],
        json!([])
    );
    port.shutdown().await;
}
