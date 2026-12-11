#[cfg(feature = "embedded")]
use ArmillaryCli::Ports::{ClientPort, Command, HostCommand};
use ArmillaryCli::{Locale, Mcp, Messages::Message};
use serde_json::json;
#[test]
fn McpControlsPreviewsAndReceiptsHaveThreeLanguagePresentations() {
    let Fixtures: serde_json::Value = serde_json::from_str(include_str!(
        "../../vendor/armillaryProtocolRust/fixtures.json"
    ))
    .unwrap();
    let Preview = Fixtures
        .as_array()
        .unwrap()
        .iter()
        .find(|Fixture| Fixture["Name"] == "MCP pinned effect preview")
        .unwrap()["Value"]
        .clone();
    let Receipt = Fixtures
        .as_array()
        .unwrap()
        .iter()
        .find(|Fixture| Fixture["Name"] == "MCP confirmed effect receipt")
        .unwrap()["Value"]
        .clone();
    for Language in ["en", "zh-Hans", "la"] {
        let Locale = Locale::New(Language);
        let mut Command = Mcp::Cli(&Locale);
        let Help = Command.render_long_help().to_string();
        assert!(Help.contains(&Locale.T(Message::McpHelp)));
        assert!(
            Command
                .try_get_matches_from(["Mcp", "Probe", "Configured"])
                .is_ok()
        );
        assert!(
            Mcp::Format(&json!({"Items":[]}), &Locale)
                .unwrap()
                .contains(&Locale.T(Message::McpEmpty))
        );
        assert!(
            ArmillaryCli::Effects::Preview(&Preview, &Locale)
                .unwrap()
                .unwrap()
                .contains(&Locale.T(Message::McpPreview))
        );
        assert!(
            ArmillaryCli::Effects::Receipt(&Receipt, &Locale)
                .unwrap()
                .unwrap()
                .contains(&Locale.T(Message::McpReceipt))
        );
    }
}
#[cfg(feature = "embedded")]
#[tokio::test]
async fn EmbeddedPortExposesSharedMcpObservationAndProbeErrors() {
    let Root = tempfile::tempdir().unwrap();
    let Host=ArmillaryHost::Host::Open(serde_json::from_value(json!({"DataDir":Root.path().join("data"),"Workspaces":{"work":Root.path()},"McpServers":[{"Id":"offline","ProtocolVersion":"2025-11-25","Transport":{"Kind":"StreamableHttp","Endpoint":"http://127.0.0.1:1/mcp"},"Workspaces":["work"],"TimeoutSeconds":1,"MaxConnections":1,"Tools":[]}]})).unwrap(), ArmillaryHost::HostExtensions::default()).await.unwrap();
    let Port = ClientPort::Embedded(Host.clone());
    assert!(
        Port.Discover()
            .await
            .unwrap()
            .Features
            .contains(&"McpTools".into())
    );
    let List = Port
        .Request(Command::Host(HostCommand::McpConnections))
        .await
        .unwrap();
    Mcp::Validate(&List).unwrap();
    assert_eq!(List["Items"][0]["Id"], "Offline");
    assert!(List["Items"][0].get("Endpoint").is_none());
    assert_eq!(
        Port.Request(Command::Host(HostCommand::ProbeMcp("Unknown".into())))
            .await
            .unwrap_err()
            .Code,
        "Mcp.Unknown"
    );
    assert_eq!(
        Port.Request(Command::Host(HostCommand::ProbeMcp("Offline".into())))
            .await
            .unwrap_err()
            .Code,
        "Mcp.Transport"
    );
    assert!(
        Host.Sessions(&ArmillaryHost::Caller::LocalOwner)
            .await
            .unwrap()
            .is_empty()
    );
    Port.Shutdown().await;
}
