use ArmillaryCli::Transport::CallDecoder;
use serde_json::json;

#[test]
fn CallStreamsAcceptDeltasWithoutIdsAndStatusEventsUnderTheirOwnIds() {
    let Call = json!({"Id":"call_1","Status":"Completed","Model":{"Route":{"Id":"pool","Revision":1},"Candidate":"brain","Recipe":{"Id":"brain","Revision":1},"Instance":{"Id":"local","Revision":1},"ProviderModel":"Fixture"},"CreatedAt":"2026-11-13T00:00:00Z","UpdatedAt":"2026-11-13T00:00:01Z"});
    let Delta = json!({"Sequence":"1","Kind":"Output.Delta","Delta":{"Block":0,"Kind":"Text","Text":"Hel"}});
    let Completed = json!({"Sequence":"2","Kind":"Call.Completed","Call":Call});
    let Stream = format!(
        "event: armillary\ndata: {Delta}\n\n: keep-alive\n\nevent: armillary\nid: call_1:2\ndata: {Completed}\n\n"
    );
    let mut Decoder = CallDecoder::New("call_1");
    // A frame split across reads is decoded once it is complete.
    let (First, Second) = Stream.as_bytes().split_at(20);
    assert!(Decoder.Push(First).unwrap().is_empty());
    let Events = Decoder.Push(Second).unwrap();
    assert_eq!(Events.len(), 2);
    assert_eq!(
        Events[0].Delta.as_ref().unwrap().Text.as_deref(),
        Some("Hel")
    );
    assert_eq!(Events[1].Kind, "Call.Completed");
    // A status event under another call's ID is refused.
    let Foreign = format!("event: armillary\nid: call_2:2\ndata: {Completed}\n\n");
    assert_eq!(
        CallDecoder::New("call_1")
            .Push(Foreign.as_bytes())
            .unwrap_err()
            .Code,
        "Events.Id"
    );
    // The Host ends a stream with the fault that ended it.
    let Fault = "event: protocol.error\ndata: {\"Code\":\"Auth.KeyRevoked\",\"Params\":{}}\n\n";
    assert_eq!(
        CallDecoder::New("call_1")
            .Push(Fault.as_bytes())
            .unwrap_err()
            .Code,
        "Auth.KeyRevoked"
    );
}

#[cfg(feature = "embedded")]
#[tokio::test]
async fn EmbeddedHostManagesPrincipalsAndKeysAsItsLocalOwner() {
    use ArmillaryCli::Ports::{ClientApiCommand, ClientPort, Command};
    let Root = tempfile::tempdir().unwrap();
    let Host = ArmillaryHost::Host::Open(
        serde_json::from_value(
            json!({"DataDir":Root.path().join("data"),"Workspaces":{"work":Root.path()}}),
        )
        .unwrap(),
        ArmillaryHost::HostExtensions::default(),
    )
    .await
    .unwrap();
    let Port = ClientPort::Embedded(Host.clone());
    let Catalog = Port
        .Request(Command::Host(ArmillaryCli::Ports::HostCommand::Drivers))
        .await
        .unwrap();
    let Seed: Vec<_> = Catalog["Items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|Manifest| Manifest["Family"] == "seed")
        .collect();
    for (Id, Capability) in [
        ("Seed", "Chat"),
        ("Seed-Images", "Image.Generate"),
        ("Seed-Video", "Video.Generate"),
    ] {
        assert!(Seed.iter().any(|Driver| {
            Driver["Id"] == Id
                && Driver["Capabilities"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(Capability))
        }));
    }
    let Request = |Command: ClientApiCommand| Port.Request(Command::ClientApi(Box::new(Command)));
    let Identity = Request(ClientApiCommand::Identity).await.unwrap();
    assert_eq!(Identity["Credential"]["Kind"], "LocalOwner");
    let Access = json!({"Scopes":["Models:Read"],"Grants":{"Models":{"Kind":"Ids","Ids":["pool"]},"Recipes":{"Kind":"Ids","Ids":[]},"Workspaces":{"Kind":"Ids","Ids":[]}}});
    let Created = Request(ClientApiCommand::CreatePrincipal(
        serde_json::from_value(json!({"Id":"reader","Name":"Reader","Access":Access})).unwrap(),
    ))
    .await
    .unwrap();
    ArmillaryProtocol::ValidateDocument("PrincipalView", &Created).unwrap();
    let Issued = Request(ClientApiCommand::CreateKey {
        Principal: "Reader".into(),
        Request: serde_json::from_value(json!({"Name":"laptop","Access":Access})).unwrap(),
    })
    .await
    .unwrap();
    ArmillaryProtocol::ValidateDocument("KeyIssued", &Issued).unwrap();
    // The issued key authenticates as its principal.
    let (_, Authenticated) = Host
        .Authenticate(Issued["Secret"].as_str().unwrap())
        .await
        .unwrap();
    assert_eq!(Authenticated.Principal.Id, "Reader");
    let KeyId = Issued["Key"]["KeyId"].as_str().unwrap().to_owned();
    let Keys = Request(ClientApiCommand::Keys {
        Principal: "Reader".into(),
        After: None,
    })
    .await
    .unwrap();
    assert_eq!(Keys["Items"][0]["KeyId"], KeyId.as_str());
    let Revoked = Request(ClientApiCommand::RevokeKey {
        Principal: "Reader".into(),
        Key: KeyId,
    })
    .await
    .unwrap();
    assert_eq!(Revoked["Status"], "Revoked");
    assert_eq!(
        Host.Authenticate(Issued["Secret"].as_str().unwrap())
            .await
            .unwrap_err()
            .Code,
        "Auth.KeyRevoked"
    );
    // A key cannot carry access its principal lacks.
    let Wider = json!({"Scopes":["Sessions:Write"],"Grants":Access["Grants"]});
    assert_eq!(
        Request(ClientApiCommand::CreateKey {
            Principal: "Reader".into(),
            Request: serde_json::from_value(json!({"Name":"wider","Access":Wider})).unwrap(),
        })
        .await
        .unwrap_err()
        .Code,
        "Auth.DelegationExceeded"
    );
    let Disabled = Request(ClientApiCommand::SetStatus {
        Principal: "Reader".into(),
        Status: ArmillaryProtocol::PrincipalStatus::Disabled,
    })
    .await
    .unwrap();
    assert_eq!(Disabled["Status"], "Disabled");
    assert_eq!(
        Request(ClientApiCommand::Models { After: None })
            .await
            .unwrap()["Items"],
        json!([])
    );
    Port.Shutdown().await;
}
