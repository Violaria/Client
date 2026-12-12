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
