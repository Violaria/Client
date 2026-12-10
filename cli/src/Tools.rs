//! Presentation of tools by the attributes their definitions declare. No
//! decision here reads a tool name.
use crate::{
    Locale,
    Messages::Message as M,
    Ports::{ClientPort, Command, HostCommand},
    Transport::{Failure, Result},
};
use ArmillaryProtocol::{ToolAttributes, ToolDefinition, ToolIsolation, ValidateDocument};
use serde_json::Value;
use std::collections::BTreeMap;

/// The attributes of every tool a Host defines, by tool name.
#[derive(Clone, Debug, Default)]
pub struct ToolCatalog {
    attributes: BTreeMap<String, ToolAttributes>,
}
impl ToolCatalog {
    /// Reads the answer of the tool definitions operation.
    pub fn parse(value: &Value) -> Result<Self> {
        let invalid = |reason: String| Failure::new("protocol.invalid", reason);
        let items = value
            .as_array()
            .ok_or_else(|| invalid("Invalid tool definitions".into()))?;
        let mut attributes = BTreeMap::new();
        for item in items {
            ValidateDocument("ToolDefinition", item).map_err(invalid)?;
            let definition: ToolDefinition =
                serde_json::from_value(item.clone()).map_err(|error| invalid(error.to_string()))?;
            attributes.insert(definition.name, definition.attributes);
        }
        Ok(Self { attributes })
    }
    pub async fn load(port: &ClientPort) -> Result<Self> {
        Self::parse(
            &port
                .request(Command::Host(HostCommand::ToolDefinitions))
                .await?,
        )
    }
    /// The key a tool is presented under. A tool the Host does not define is
    /// presented under its own name, as the Host records such a call.
    pub fn displayKey<'a>(&'a self, name: &'a str) -> &'a str {
        self.attributes
            .get(name)
            .map_or(name, |attributes| attributes.displayKey.as_str())
    }
    /// The name a tool is shown by: the text of its display key, or the tool
    /// name when this client has no text for the key.
    /// A worker tool that runs as a plain process says so after its name.
    pub fn label(&self, name: &str, locale: &Locale) -> String {
        let label = self.plainLabel(name, locale);
        match self
            .attributes
            .get(name)
            .and_then(|attributes| attributes.isolation.as_ref())
        {
            Some(ToolIsolation::Process) => locale.t(M::ToolProcessIsolated { tool: &label }),
            Some(ToolIsolation::Sandbox) | None => label,
        }
    }
    fn plainLabel(&self, name: &str, locale: &Locale) -> String {
        let message = match self.displayKey(name) {
            "file.read" => M::ToolRead,
            "file.inspect" => M::ToolInspectFile,
            "file.glob" => M::ToolGlob,
            "file.grep" => M::ToolGrep,
            "command" => M::ToolExec,
            "file.write" => M::ToolWrite,
            "file.edit" | "NotebookEdit" => M::ToolEdit,
            "dialogue.ask" => M::ToolAskUser,
            "dialogue.enterPlan" => M::ToolEnterPlan,
            "dialogue.exitPlan" => M::ToolExitPlan,
            // The tools of folders are not in the list of the Host: their key is the name.
            "WebBrowser" => M::ToolBrowser,
            "EditorDiagnostics" => M::ToolEditor,
            "PushNotification" => M::ToolNotification,
            _ => return name.into(),
        };
        locale.t(message)
    }
    /// Whether the results of a tool are presented as research.
    pub fn presentsResearch(&self, name: &str) -> bool {
        matches!(self.displayKey(name), "research.search" | "research.fetch")
    }
}

/// The tool catalog of one Host, read when a presentation first needs it.
pub struct ToolSource<'a> {
    port: &'a ClientPort,
    catalog: tokio::sync::OnceCell<ToolCatalog>,
}
impl<'a> ToolSource<'a> {
    pub fn new(port: &'a ClientPort) -> Self {
        Self {
            port,
            catalog: tokio::sync::OnceCell::new(),
        }
    }
    pub async fn catalog(&self) -> Result<&ToolCatalog> {
        self.catalog
            .get_or_try_init(|| ToolCatalog::load(self.port))
            .await
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    use serde_json::json;

    fn definition(name: &str, displayKey: &str) -> Value {
        json!({"name":name,"description":"","inputSchema":{},"outputSchema":{},"sideEffect":"none","implementationDigest":"a".repeat(64),"attributes":{"displayKey":displayKey,"approval":{"kind":"never"},"scope":"both","capture":true,"selfRecorded":false}})
    }
    #[test]
    fn presentationFollowsTheDisplayKeyAndNeverTheToolName() {
        let catalog = ToolCatalog::parse(&json!([
            definition("Read", "file.write"),
            definition("Lookup", "research.search"),
            definition("WebFetch", "worker"),
        ]))
        .unwrap();
        for language in crate::Registry::LANGUAGES {
            let locale = Locale::new(language);
            assert_eq!(catalog.label("Read", &locale), locale.t(M::ToolWrite));
            assert_eq!(catalog.label("WebFetch", &locale), "WebFetch");
            assert_eq!(catalog.label("Undefined", &locale), "Undefined");
            assert_eq!(ToolCatalog::default().label("Read", &locale), "Read");
        }
        assert!(catalog.presentsResearch("Lookup"));
        assert!(!catalog.presentsResearch("WebFetch"));
        assert!(!catalog.presentsResearch("WebSearch"));
        assert_eq!(catalog.displayKey("Undefined"), "Undefined");
    }
    #[test]
    fn aProcessIsolatedWorkerToolIsMarkedAndASandboxedOneIsNot() {
        let isolated = |name: &str, isolation: &str| {
            let mut value = definition(name, "worker");
            value["attributes"]["isolation"] = json!(isolation);
            value
        };
        let catalog = ToolCatalog::parse(&json!([
            isolated("vision.read", "process"),
            isolated("speech.read", "sandbox"),
        ]))
        .unwrap();
        for language in crate::Registry::LANGUAGES {
            let locale = Locale::new(language);
            let marked = catalog.label("vision.read", &locale);
            assert!(marked.starts_with("vision.read") && marked.len() > "vision.read".len());
            assert_eq!(
                marked,
                locale.t(M::ToolProcessIsolated {
                    tool: "vision.read"
                })
            );
            assert_eq!(catalog.label("speech.read", &locale), "speech.read");
        }
    }
    #[test]
    fn definitionsWithoutAttributesAreRefused() {
        let mut incomplete = definition("Read", "file.read");
        incomplete.as_object_mut().unwrap().remove("attributes");
        for value in [json!({}), json!([incomplete])] {
            assert_eq!(
                ToolCatalog::parse(&value).unwrap_err().code,
                "protocol.invalid"
            );
        }
    }
    #[cfg(feature = "embedded")]
    #[tokio::test]
    async fn embeddedHostDefinitionsCarryTheKeysThisClientLabels() {
        let directory = tempfile::tempdir().unwrap();
        let config = directory.path().join("host.json");
        std::fs::write(
            &config,
            json!({"dataDir":directory.path().join("data"),"workspaces":{"w":directory.path()},"readDescription":"Read workspace text."}).to_string(),
        )
        .unwrap();
        let port = ClientPort::local(&config).await.unwrap();
        let source = ToolSource::new(&port);
        let catalog = source.catalog().await.unwrap();
        let locale = Locale::new("en");
        assert_eq!(catalog.displayKey("Read"), "file.read");
        assert_eq!(catalog.label("Read", &locale), locale.t(M::ToolRead));
        assert!(!catalog.presentsResearch("Read"));
        port.shutdown().await;
    }
}
