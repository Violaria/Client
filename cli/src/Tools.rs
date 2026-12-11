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
    Attributes: BTreeMap<String, ToolAttributes>,
}
impl ToolCatalog {
    /// Reads the answer of the tool definitions operation.
    pub fn Parse(Value: &Value) -> Result<Self> {
        let Invalid = |Reason: String| Failure::New("Protocol.Invalid", Reason);
        let Items = Value
            .as_array()
            .ok_or_else(|| Invalid("Invalid tool definitions".into()))?;
        let mut Attributes = BTreeMap::new();
        for Item in Items {
            ValidateDocument("ToolDefinition", Item).map_err(Invalid)?;
            let Definition: ToolDefinition =
                serde_json::from_value(Item.clone()).map_err(|Error| Invalid(Error.to_string()))?;
            Attributes.insert(Definition.Name, Definition.Attributes);
        }
        Ok(Self { Attributes })
    }
    pub async fn Load(Port: &ClientPort) -> Result<Self> {
        Self::Parse(
            &Port
                .Request(Command::Host(HostCommand::ToolDefinitions))
                .await?,
        )
    }
    /// The key a tool is presented under. A tool the Host does not define is
    /// presented under its own name, as the Host records such a call.
    pub fn DisplayKey<'a>(&'a self, Name: &'a str) -> &'a str {
        self.Attributes
            .get(Name)
            .map_or(Name, |Attributes| Attributes.DisplayKey.as_str())
    }
    /// The name a tool is shown by: the text of its display key, or the tool
    /// name when this client has no text for the key.
    /// A worker tool that runs as a plain process says so after its name.
    pub fn Label(&self, Name: &str, Locale: &Locale) -> String {
        let Label = self.PlainLabel(Name, Locale);
        match self
            .Attributes
            .get(Name)
            .and_then(|Attributes| Attributes.Isolation.as_ref())
        {
            Some(ToolIsolation::Process) => Locale.T(M::ToolProcessIsolated { Tool: &Label }),
            Some(ToolIsolation::Sandbox) | None => Label,
        }
    }
    fn PlainLabel(&self, Name: &str, Locale: &Locale) -> String {
        let Phrase = match self.DisplayKey(Name) {
            "File.Read" => M::ToolRead,
            "File.Inspect" => M::ToolInspectFile,
            "File.Glob" => M::ToolGlob,
            "File.Grep" => M::ToolGrep,
            "Command" => M::ToolExec,
            "File.Write" => M::ToolWrite,
            "File.Edit" | "NotebookEdit" => M::ToolEdit,
            "Dialogue.Ask" => M::ToolAskUser,
            "Dialogue.EnterPlan" => M::ToolEnterPlan,
            "Dialogue.ExitPlan" => M::ToolExitPlan,
            // The tools of folders are not in the list of the Host: their key is the name.
            "WebBrowser" => M::ToolBrowser,
            "EditorDiagnostics" => M::ToolEditor,
            "PushNotification" => M::ToolNotification,
            _ => return Name.into(),
        };
        Locale.T(Phrase)
    }
    /// Whether the results of a tool are presented as research.
    pub fn PresentsResearch(&self, Name: &str) -> bool {
        matches!(self.DisplayKey(Name), "Research.Search" | "Research.Fetch")
    }
}

/// The tool catalog of one Host, read when a presentation first needs it.
pub struct ToolSource<'a> {
    Port: &'a ClientPort,
    Catalog: tokio::sync::OnceCell<ToolCatalog>,
}
impl<'a> ToolSource<'a> {
    pub fn New(Port: &'a ClientPort) -> Self {
        Self {
            Port,
            Catalog: tokio::sync::OnceCell::new(),
        }
    }
    pub async fn Catalog(&self) -> Result<&ToolCatalog> {
        self.Catalog
            .get_or_try_init(|| ToolCatalog::Load(self.Port))
            .await
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    use serde_json::json;

    fn Definition(Name: &str, DisplayKey: &str) -> Value {
        json!({"Name":Name,"Description":"","InputSchema":{},"OutputSchema":{},"SideEffect":"None","ImplementationDigest":"a".repeat(64),"Attributes":{"DisplayKey":DisplayKey,"Approval":{"Kind":"Never"},"Scope":"Both","Capture":true,"SelfRecorded":false}})
    }
    #[test]
    fn PresentationFollowsTheDisplayKeyAndNeverTheToolName() {
        let Catalog = ToolCatalog::Parse(&json!([
            Definition("Read", "File.Write"),
            Definition("Lookup", "Research.Search"),
            Definition("WebFetch", "worker"),
        ]))
        .unwrap();
        for Language in crate::Registry::Languages {
            let Locale = Locale::New(Language);
            assert_eq!(Catalog.Label("Read", &Locale), Locale.T(M::ToolWrite));
            assert_eq!(Catalog.Label("WebFetch", &Locale), "WebFetch");
            assert_eq!(Catalog.Label("Undefined", &Locale), "Undefined");
            assert_eq!(ToolCatalog::default().Label("Read", &Locale), "Read");
        }
        assert!(Catalog.PresentsResearch("Lookup"));
        assert!(!Catalog.PresentsResearch("WebFetch"));
        assert!(!Catalog.PresentsResearch("WebSearch"));
        assert_eq!(Catalog.DisplayKey("Undefined"), "Undefined");
    }
    #[test]
    fn AProcessIsolatedWorkerToolIsMarkedAndASandboxedOneIsNot() {
        let Isolated = |Name: &str, Isolation: &str| {
            let mut Value = Definition(Name, "Worker");
            Value["Attributes"]["Isolation"] = json!(Isolation);
            Value
        };
        let Catalog = ToolCatalog::Parse(&json!([
            Isolated("Vision.Read", "Process"),
            Isolated("Speech.Read", "Sandbox"),
        ]))
        .unwrap();
        for Language in crate::Registry::Languages {
            let Locale = Locale::New(Language);
            let Marked = Catalog.Label("Vision.Read", &Locale);
            assert!(Marked.starts_with("Vision.Read") && Marked.len() > "Vision.Read".len());
            assert_eq!(
                Marked,
                Locale.T(M::ToolProcessIsolated {
                    Tool: "Vision.Read"
                })
            );
            assert_eq!(Catalog.Label("Speech.Read", &Locale), "Speech.Read");
        }
    }
    #[test]
    fn DefinitionsWithoutAttributesAreRefused() {
        let mut Incomplete = Definition("Read", "File.Read");
        Incomplete.as_object_mut().unwrap().remove("Attributes");
        for Value in [json!({}), json!([Incomplete])] {
            assert_eq!(
                ToolCatalog::Parse(&Value).unwrap_err().Code,
                "Protocol.Invalid"
            );
        }
    }
    #[cfg(feature = "embedded")]
    #[tokio::test]
    async fn EmbeddedHostDefinitionsCarryTheKeysThisClientLabels() {
        let Directory = tempfile::tempdir().unwrap();
        let Config = Directory.path().join("host.json");
        std::fs::write(
            &Config,
            json!({"DataDir":Directory.path().join("data"),"Workspaces":{"w":Directory.path()},"readDescription":"Read workspace text."}).to_string(),
        )
        .unwrap();
        let Port = ClientPort::Local(&Config).await.unwrap();
        let Source = ToolSource::New(&Port);
        let Catalog = Source.Catalog().await.unwrap();
        let Locale = Locale::New("en");
        assert_eq!(Catalog.DisplayKey("Read"), "File.Read");
        assert_eq!(Catalog.Label("Read", &Locale), Locale.T(M::ToolRead));
        assert!(!Catalog.PresentsResearch("Read"));
        Port.Shutdown().await;
    }
}
