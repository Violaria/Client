#[cfg(feature = "embedded")]
use ArmillaryCli::Ports::{ClientPort, Command, HostCommand};
use ArmillaryCli::{Locale, Mcp, Messages::Message};
use serde_json::json;
#[test]
fn mcpControlsPreviewsAndReceiptsHaveThreeLanguagePresentations() {
    let fixtures: serde_json::Value = serde_json::from_str(include_str!(
        "../../vendor/armillaryProtocolRust/fixtures.json"
    ))
    .unwrap();
    let preview = fixtures
        .as_array()
        .unwrap()
        .iter()
        .find(|fixture| fixture["name"] == "MCP pinned effect preview")
        .unwrap()["value"]
        .clone();
    let receipt = fixtures
        .as_array()
        .unwrap()
        .iter()
        .find(|fixture| fixture["name"] == "MCP confirmed effect receipt")
        .unwrap()["value"]
        .clone();
    for language in ["en", "zh-Hans", "la"] {
        let locale = Locale::new(language);
        let mut command = Mcp::cli(&locale);
        let help = command.render_long_help().to_string();
        assert!(help.contains(&locale.t(Message::McpHelp)));
        assert!(
            command
                .try_get_matches_from(["mcp", "probe", "configured"])
                .is_ok()
        );
        assert!(
            Mcp::format(&json!({"items":[]}), &locale)
                .unwrap()
                .contains(&locale.t(Message::McpEmpty))
        );
        assert!(
            ArmillaryCli::Effects::preview(&preview, &locale)
                .unwrap()
                .unwrap()
                .contains(&locale.t(Message::McpPreview))
        );
        assert!(
            ArmillaryCli::Effects::receipt(&receipt, &locale)
                .unwrap()
                .unwrap()
                .contains(&locale.t(Message::McpReceipt))
        );
    }
}
#[cfg(feature = "embedded")]
#[tokio::test]
async fn embeddedPortExposesSharedMcpObservationAndProbeErrors() {
    let root = tempfile::tempdir().unwrap();
    let host=ArmillaryHost::Host::open(serde_json::from_value(json!({"dataDir":root.path().join("data"),"workspaces":{"work":root.path()},"mcpServers":[{"id":"offline","protocolVersion":"2025-11-25","transport":{"kind":"streamableHttp","endpoint":"http://127.0.0.1:1/mcp"},"workspaces":["work"],"timeoutSeconds":1,"maxConnections":1,"tools":[]}]})).unwrap(), ArmillaryHost::HostExtensions::default()).await.unwrap();
    let port = ClientPort::Embedded(host.clone());
    assert!(
        port.discover()
            .await
            .unwrap()
            .features
            .contains(&"mcpTools".into())
    );
    let list = port
        .request(Command::Host(HostCommand::McpConnections))
        .await
        .unwrap();
    Mcp::validate(&list).unwrap();
    assert_eq!(list["items"][0]["id"], "offline");
    assert!(list["items"][0].get("endpoint").is_none());
    assert_eq!(
        port.request(Command::Host(HostCommand::ProbeMcp("unknown".into())))
            .await
            .unwrap_err()
            .code,
        "mcp.unknown"
    );
    assert_eq!(
        port.request(Command::Host(HostCommand::ProbeMcp("offline".into())))
            .await
            .unwrap_err()
            .code,
        "mcp.transport"
    );
    assert!(
        host.sessions(&ArmillaryHost::Caller::LocalOwner)
            .await
            .unwrap()
            .is_empty()
    );
    port.shutdown().await;
}
