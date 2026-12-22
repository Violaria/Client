use super::Submission::{DurableSubmission, StateDirectory, SubmissionRequest};
use crate::{
    Gateway,
    Ports::{ClientPort, Command, ConfigCommand, GatewayCommand},
    Transport::{Failure, Result},
};
use ArmillaryProtocol::{ConfigurationKinds, GatewayConfigurationKinds};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

fn GatewayKind(Kind: &str) -> bool {
    GatewayConfigurationKinds
        .iter()
        .any(|(Name, _)| *Name == Kind)
}

fn Schema(Kind: &str) -> Result<&'static str> {
    ConfigurationKinds
        .iter()
        .chain(GatewayConfigurationKinds)
        .find_map(|(Name, Schema)| (*Name == Kind).then_some(*Schema))
        .ok_or_else(|| Failure::New("Config.Kind", "Unknown configuration kind"))
}

fn Checked(Kind: &str, Value: &Value) -> Result<()> {
    ArmillaryProtocol::ValidateDocument(Schema(Kind)?, Value)
        .map_err(|Error| Failure::New("Config.Input", Error))
}

fn UnwrapGateway(Kind: &str, Response: Value) -> Result<Value> {
    if Response["Kind"] != Kind {
        return Err(Failure::New(
            "Protocol.Identity",
            "Configuration belongs to another kind",
        ));
    }
    let Value = Response["Value"].clone();
    Checked(Kind, &Value)?;
    Ok(Value)
}

async fn Read(Port: &ClientPort, Kind: &str, Id: &str, Revision: u64) -> Result<Value> {
    let Value = if GatewayKind(Kind) {
        UnwrapGateway(
            Kind,
            Port.Request(Command::Gateway(Gateway::Get(Kind, Id, Revision)?))
                .await?,
        )?
    } else {
        Port.Request(Command::Config(ConfigCommand::Get {
            Kind: Kind.into(),
            Id: Id.into(),
            Revision,
        }))
        .await?
    };
    Checked(Kind, &Value)?;
    let Root = (Kind == "Recipes")
        .then(|| Id.strip_suffix("@root"))
        .flatten();
    if (Value["Id"] != Id && !Root.is_some_and(|Name| Value["Id"] == Name))
        || Value["Revision"] != Revision
    {
        return Err(Failure::New(
            "Protocol.Identity",
            "Configuration returned a different revision",
        ));
    }
    Ok(Value)
}

async fn Revisions(Port: &ClientPort, Kind: &str) -> Result<Vec<Value>> {
    Schema(Kind)?;
    if !GatewayKind(Kind) {
        let Page = Port
            .Request(Command::Config(ConfigCommand::List(Kind.into())))
            .await?;
        let Documents = Page.as_array().ok_or_else(|| {
            Failure::New("Protocol.Invalid", "Configuration list requires an array")
        })?;
        for Document in Documents {
            Checked(Kind, Document)?;
        }
        return Ok(Documents.clone());
    }
    let mut Documents = Vec::new();
    let mut Cursor: Option<String> = None;
    loop {
        let Page = Port
            .Request(Command::Gateway(Gateway::List(
                Kind,
                200,
                Cursor.as_deref(),
            )?))
            .await?;
        ArmillaryProtocol::ValidateDocument("GatewayConfigPage", &Page)
            .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
        for Item in Page["Items"].as_array().expect("validated gateway page") {
            Documents.push(UnwrapGateway(Kind, Item.clone())?);
        }
        let Some(Next) = Page["NextId"].as_str() else {
            return Ok(Documents);
        };
        if Cursor.as_deref().is_some_and(|Before| Before >= Next) {
            return Err(Failure::New(
                "Protocol.Identity",
                "Configuration cursor did not advance",
            ));
        }
        Cursor = Some(Next.to_owned());
    }
}

pub async fn List(Port: &ClientPort, Kind: &str, History: bool) -> Result<Value> {
    let mut Documents = Revisions(Port, Kind).await?;
    if History && GatewayKind(Kind) {
        let Latest = Documents.clone();
        for Document in Latest {
            let Id = Document["Id"].as_str().expect("validated identity");
            for Revision in 1..Document["Revision"].as_u64().expect("validated revision") {
                Documents.push(Read(Port, Kind, Id, Revision).await?);
            }
        }
    }
    Documents.sort_by(|Left, Right| {
        Left["Id"]
            .as_str()
            .cmp(&Right["Id"].as_str())
            .then_with(|| Right["Revision"].as_u64().cmp(&Left["Revision"].as_u64()))
    });
    if History {
        return Ok(json!(Documents));
    }
    let mut Latest: BTreeMap<String, Value> = BTreeMap::new();
    for Document in Documents {
        let Id = Document["Id"]
            .as_str()
            .expect("validated identity")
            .to_owned();
        Latest.entry(Id).or_insert(Document);
    }
    Ok(json!(Latest.into_values().collect::<Vec<_>>()))
}

/// The newest revision of each instance.
pub async fn Instances(Port: &ClientPort) -> Result<Vec<Value>> {
    Ok(List(Port, "Instances", false)
        .await?
        .as_array()
        .map_or_else(Default::default, Clone::clone))
}
/// Human-facing names only. API documents retain the driver ID.
pub(crate) fn DriverName(Id: &str) -> &str {
    match Id {
        "Meta" => "Muse",
        "LMStudio" => "LM Studio",
        _ => Id,
    }
}
fn MatchesDriver(Instance: &Value, Name: &str) -> bool {
    Instance["Driver"]
        .as_str()
        .is_some_and(|Id| Id == Name || DriverName(Id) == Name)
}
/// How an instance is written where its driver tells it apart: `Driver/Name`.
pub fn QualifiedName(Instance: &Value) -> String {
    format!(
        "{}/{}",
        DriverName(crate::Present::OptionalText(&Instance["Driver"])),
        InstanceName(Instance)
    )
}
/// The name of an instance: its display name, or its ID when it has none.
pub fn InstanceName(Instance: &Value) -> &str {
    Instance["DisplayName"]
        .as_str()
        .filter(|Name| !Name.is_empty())
        .or_else(|| Instance["Id"].as_str())
        .unwrap_or_default()
}
/// The instance an argument names: its ID, `Driver/Name`, or a name only one instance has.
/// The text before the first `/` counts as a driver only when an instance uses that driver.
pub fn NamedInstance<'a>(Instances: &'a [Value], Argument: &str) -> Result<&'a Value> {
    if let Some(Instance) = Instances.iter().find(|Instance| Instance["Id"] == Argument) {
        return Ok(Instance);
    }
    let Qualified = Argument.split_once('/').filter(|(Driver, _)| {
        Instances
            .iter()
            .any(|Instance| MatchesDriver(Instance, Driver))
    });
    let Matches: Vec<&Value> = Instances
        .iter()
        .filter(|Instance| match Qualified {
            Some((Driver, Name)) => {
                MatchesDriver(Instance, Driver) && InstanceName(Instance) == Name
            }
            None => InstanceName(Instance) == Argument,
        })
        .collect();
    match Matches.as_slice() {
        [Instance] => Ok(Instance),
        [] => {
            let mut Fault = Failure::New("Instance.NotFound", "No instance has this ID or name");
            Fault.Params["Instance"] = json!(Argument);
            Err(Fault)
        }
        _ => {
            let mut Fault = Failure::New("Instance.Ambiguous", "Several instances use this name");
            Fault.Params["Instances"] = json!(
                Matches
                    .iter()
                    .map(|Instance| QualifiedName(Instance))
                    .collect::<Vec<_>>()
            );
            Err(Fault)
        }
    }
}
/// Deletes a configuration at the revision read just before.
pub async fn Delete(Port: &ClientPort, Kind: &str, Id: &str) -> Result<Value> {
    if GatewayKind(Kind) {
        return Err(Failure::New(
            "Argument.Kind",
            "Gateway configurations are deleted with the gateway command",
        ));
    }
    let Current = Get(Port, Kind, Id, None).await?;
    let Expected = Current["Revision"]
        .as_u64()
        .ok_or_else(|| Failure::New("Protocol.Invalid", "Configuration requires a revision"))?;
    // An instance is named by its display name and deleted by its ID.
    let Id = Current["Id"]
        .as_str()
        .ok_or_else(|| Failure::New("Protocol.Invalid", "Configuration requires an ID"))?;
    let Deletion = Port
        .Request(Command::Config(ConfigCommand::Delete {
            Kind: Kind.into(),
            Id: Id.into(),
            Expected,
        }))
        .await?;
    ArmillaryProtocol::ValidateDocument("ConfigDeletion", &Deletion)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    Ok(Deletion)
}

pub async fn Get(Port: &ClientPort, Kind: &str, Id: &str, Revision: Option<u64>) -> Result<Value> {
    if Kind == "Instances" {
        let Instances = Instances(Port).await?;
        let Instance = NamedInstance(&Instances, Id)?;
        let Id = Instance["Id"].as_str().expect("validated identity");
        return match Revision {
            Some(Revision) => Read(Port, Kind, Id, Revision).await,
            None => Ok(Instance.clone()),
        };
    }
    if let Some(Revision) = Revision {
        return Read(Port, Kind, Id, Revision).await;
    }
    let Documents = Revisions(Port, Kind).await?;
    let Latest = |Key: &str| {
        Documents
            .iter()
            .filter(|Value| Value["Id"] == Key)
            .max_by_key(|Value| Value["Revision"].as_u64())
    };
    if let Some(Value) = Latest(Id) {
        return Ok(Value.clone());
    }
    // Only the Host can confirm that a bare ID owns this alias.
    if Kind == "Recipes"
        && let Some(Family) = Id.strip_suffix("@root")
        && let Some(Value) = Latest(Family)
    {
        return Read(
            Port,
            Kind,
            Id,
            Value["Revision"].as_u64().expect("validated revision"),
        )
        .await;
    }
    Err(Failure::New(
        "Config.NotFound",
        "Configuration does not exist",
    ))
}

// Keep the former research journal's payload and location so its unresolved intents recover here.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Publication {
    Kind: String,
    Expected: u64,
    Body: Value,
}
impl Publication {
    fn MatchesBody(&self, Actual: &Value) -> bool {
        if self.Body == *Actual {
            return true;
        }
        crate::PromptLanguages::Folded(&self.Kind, &self.Body).0
            == crate::PromptLanguages::Folded(&self.Kind, Actual).0
    }

    async fn FromFile(Port: &ClientPort, Kind: &str, Path: &str) -> Result<Self> {
        let mut Body = Gateway::ReadConfiguration(Path)?;
        if Kind == "RecipeFamilies" && Body.get("Revision").is_none() {
            let Id = Body["Id"]
                .as_str()
                .ok_or_else(|| Failure::New("Config.Input", "Recipe family requires an id"))?;
            let Current = match Get(Port, Kind, Id, None).await {
                Ok(Saved) => {
                    if let Some(Fields) = Saved.as_object() {
                        let mut Existing = Fields.clone();
                        Existing.remove("Revision");
                        if Body.as_object() == Some(&Existing) {
                            return Ok(Self {
                                Kind: Kind.into(),
                                Expected: Saved["Revision"].as_u64().expect("validated revision")
                                    - 1,
                                Body: Saved,
                            });
                        }
                    }
                    Saved["Revision"].as_u64().expect("validated revision")
                }
                Err(Error) if Error.Code == "Config.NotFound" => 0,
                Err(Error) => return Err(Error),
            };
            Body["Revision"] = json!(
                Current
                    .checked_add(1)
                    .ok_or_else(|| Failure::New("Config.Input", "Revision overflow"))?
            );
        }
        let Expected = Body["Revision"]
            .as_u64()
            .and_then(|Number| Number.checked_sub(1))
            .ok_or_else(|| {
                Failure::New("Config.Input", "Configuration needs a positive revision")
            })?;
        Ok(Self {
            Kind: Kind.into(),
            Expected,
            Body,
        })
    }
}
impl SubmissionRequest for Publication {
    const Schema: &'static str = "GatewayPublishRequest";
    const Receipt: &'static str = "GatewayConfiguration";
    fn Command(&self, _Session: String, Key: String) -> Command {
        if GatewayKind(&self.Kind) {
            Command::Gateway(GatewayCommand {
                Operation: crate::Registry::GatewayOperation::ConfigurationsPublish,
                Input: json!({"ExpectedRevision":self.Expected,"OperationId":Key,"Configuration":{"Kind":self.Kind,"Value":self.Body}}),
            })
        } else {
            Command::Config(ConfigCommand::Publish {
                Kind: self.Kind.clone(),
                Expected: self.Expected,
                Body: self.Body.clone(),
            })
        }
    }
    fn ValidateRequest(&self) -> Result<()> {
        Checked(&self.Kind, &self.Body)?;
        if self.Expected.checked_add(1) != self.Body["Revision"].as_u64() {
            return Err(Failure::New(
                "Config.Input",
                "Publication does not follow its expected revision",
            ));
        }
        Ok(())
    }
    fn CustomReceipt(&self, Value: &Value, _Session: &str) -> Result<bool> {
        let Actual = if GatewayKind(&self.Kind) {
            UnwrapGateway(&self.Kind, Value.clone())?
        } else {
            Value.clone()
        };
        if !self.MatchesBody(&Actual) {
            return Err(Failure::New(
                "Config.RevisionConflict",
                "Published content differs from the saved document",
            ));
        }
        Ok(true)
    }
}

fn Journal(Scope: &str, Directory: &Path) -> Result<DurableSubmission<Publication>> {
    DurableSubmission::Open(&Directory.join("publication"), Scope, "Config")
}

pub fn Pending(Scope: &str) -> Result<Value> {
    PendingIn(Scope, &StateDirectory()?.join("research"))
}

pub fn PendingIn(Scope: &str, Directory: &Path) -> Result<Value> {
    Ok(json!(Journal(Scope, Directory)?.Pending()?))
}

pub async fn Publish(Port: &ClientPort, Scope: &str, File: Option<(&str, &str)>) -> Result<Value> {
    PublishIn(Port, Scope, &StateDirectory()?.join("research"), File).await
}

pub async fn PublishIn(
    Port: &ClientPort,
    Scope: &str,
    Directory: &Path,
    File: Option<(&str, &str)>,
) -> Result<Value> {
    let Store = Journal(Scope, Directory)?;
    let Pending = match File {
        Some((Kind, Path)) => {
            Store.Prepare(Publication::FromFile(Port, Kind, Path).await?, None)?
        }
        None => Store
            .Pending()?
            .ok_or_else(|| Failure::New("Submission.Empty", "No pending configuration"))?,
    };
    let Request = &Pending.Request;
    let Id = Request.Body["Id"].as_str().expect("validated identity");
    let Revision = Request.Body["Revision"]
        .as_u64()
        .expect("validated revision");
    match Read(Port, &Request.Kind, Id, Revision).await {
        Ok(Value) => {
            Store.Confirmed()?;
            if !Request.MatchesBody(&Value) {
                return Err(Failure::New(
                    "Config.RevisionConflict",
                    "The immutable revision contains another document",
                ));
            }
            Ok(Value)
        }
        Err(Error)
            if Error.Class == ArmillaryProtocol::FaultClass::NotFound
                || matches!(
                    Error.Code.as_str(),
                    "Config.Missing" | "Config.NotFound" | "Gateway.NotFound"
                ) =>
        {
            let Response = Store.Submit(Port, &Pending).await?;
            if GatewayKind(&Request.Kind) {
                UnwrapGateway(&Request.Kind, Response)
            } else {
                Ok(Response)
            }
        }
        Err(Error) => Err(Error),
    }
}

#[cfg(test)]
mod InstanceNameTests {
    use super::*;
    fn Fixture() -> Vec<Value> {
        vec![
            json!({"Id":"9ca764d3-81ff-44d0-917e-9e45b26b711e","Revision":3,"Driver":"vLLM","DisplayName":"Local LLM"}),
            json!({"Id":"7ccbacbc-0000-4000-8000-000000000001","Revision":1,"Driver":"Seed","DisplayName":"Platform"}),
            json!({"Id":"7ccbacbc-0000-4000-8000-000000000002","Revision":2,"Driver":"DeepSeek","DisplayName":"Platform"}),
            json!({"Id":"Provider@Platform","Revision":4,"Driver":"Provider"}),
        ]
    }
    #[test]
    fn DisplayNamesAndStableDriverIdsResolveTheSameInstance() {
        for (Driver, Name) in [("Meta", "Muse"), ("LMStudio", "LM Studio")] {
            let Instances = [json!({"Id":"id","Driver":Driver,"DisplayName":"Local"})];
            assert_eq!(QualifiedName(&Instances[0]), format!("{Name}/Local"));
            for Alias in [Name, Driver] {
                assert_eq!(
                    NamedInstance(&Instances, &format!("{Alias}/Local")).unwrap()["Driver"],
                    Driver
                );
            }
        }
    }
    #[test]
    fn InstancesResolveByIdQualifiedNameAndName() {
        let Instances = Fixture();
        let Id = |Argument: &str| {
            NamedInstance(&Instances, Argument).map(|Instance| Instance["Id"].clone())
        };
        assert_eq!(
            Id("9ca764d3-81ff-44d0-917e-9e45b26b711e").unwrap(),
            "9ca764d3-81ff-44d0-917e-9e45b26b711e"
        );
        assert_eq!(
            Id("Local LLM").unwrap(),
            "9ca764d3-81ff-44d0-917e-9e45b26b711e"
        );
        assert_eq!(
            Id("Seed/Platform").unwrap(),
            "7ccbacbc-0000-4000-8000-000000000001"
        );
        assert_eq!(Id("Provider@Platform").unwrap(), "Provider@Platform");
        assert_eq!(
            Id("Provider/Provider@Platform").unwrap(),
            "Provider@Platform"
        );
        let Ambiguous = Id("Platform").unwrap_err();
        assert_eq!(Ambiguous.Code, "Instance.Ambiguous");
        assert_eq!(
            Ambiguous.Params["Instances"],
            json!(["Seed/Platform", "DeepSeek/Platform"])
        );
        assert_eq!(Id("vLLM/Other").unwrap_err().Code, "Instance.NotFound");
        assert_eq!(
            Id("Unknown/Local LLM").unwrap_err().Code,
            "Instance.NotFound"
        );
    }
}
