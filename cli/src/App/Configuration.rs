use super::Submission::{DurableSubmission, SubmissionRequest, stateDirectory};
use crate::{
    Gateway,
    Ports::{ClientPort, Command, ConfigCommand, GatewayCommand},
    Transport::{Failure, Result},
};
use ArmillaryProtocol::{ConfigurationKinds, GatewayConfigurationKinds};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

fn gatewayKind(kind: &str) -> bool {
    GatewayConfigurationKinds
        .iter()
        .any(|(name, _)| *name == kind)
}

fn schema(kind: &str) -> Result<&'static str> {
    ConfigurationKinds
        .iter()
        .chain(GatewayConfigurationKinds)
        .find_map(|(name, schema)| (*name == kind).then_some(*schema))
        .ok_or_else(|| Failure::new("config.kind", "Unknown configuration kind"))
}

fn checked(kind: &str, value: &Value) -> Result<()> {
    ArmillaryProtocol::ValidateDocument(schema(kind)?, value)
        .map_err(|error| Failure::new("config.input", error))
}

fn unwrapGateway(kind: &str, response: Value) -> Result<Value> {
    if response["kind"] != kind {
        return Err(Failure::new(
            "protocol.identity",
            "Configuration belongs to another kind",
        ));
    }
    let value = response["value"].clone();
    checked(kind, &value)?;
    Ok(value)
}

async fn read(port: &ClientPort, kind: &str, id: &str, revision: u64) -> Result<Value> {
    let value = if gatewayKind(kind) {
        unwrapGateway(
            kind,
            port.request(Command::Gateway(Gateway::get(kind, id, revision)?))
                .await?,
        )?
    } else {
        port.request(Command::Config(ConfigCommand::Get {
            kind: kind.into(),
            id: id.into(),
            revision,
        }))
        .await?
    };
    checked(kind, &value)?;
    let root = (kind == "recipes")
        .then(|| id.strip_suffix("@root"))
        .flatten();
    if (value["id"] != id && !root.is_some_and(|name| value["id"] == name))
        || value["revision"] != revision
    {
        return Err(Failure::new(
            "protocol.identity",
            "Configuration returned a different revision",
        ));
    }
    Ok(value)
}

async fn revisions(port: &ClientPort, kind: &str) -> Result<Vec<Value>> {
    schema(kind)?;
    if !gatewayKind(kind) {
        let page = port
            .request(Command::Config(ConfigCommand::List(kind.into())))
            .await?;
        let documents = page.as_array().ok_or_else(|| {
            Failure::new("protocol.invalid", "Configuration list requires an array")
        })?;
        for document in documents {
            checked(kind, document)?;
        }
        return Ok(documents.clone());
    }
    let mut documents = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let page = port
            .request(Command::Gateway(Gateway::list(
                kind,
                200,
                cursor.as_deref(),
            )?))
            .await?;
        ArmillaryProtocol::ValidateDocument("GatewayConfigPage", &page)
            .map_err(|error| Failure::new("protocol.invalid", error))?;
        for item in page["items"].as_array().expect("validated gateway page") {
            documents.push(unwrapGateway(kind, item.clone())?);
        }
        let Some(next) = page["nextId"].as_str() else {
            return Ok(documents);
        };
        if cursor.as_deref().is_some_and(|before| before >= next) {
            return Err(Failure::new(
                "protocol.identity",
                "Configuration cursor did not advance",
            ));
        }
        cursor = Some(next.to_owned());
    }
}

pub async fn list(port: &ClientPort, kind: &str, history: bool) -> Result<Value> {
    let mut documents = revisions(port, kind).await?;
    if history && gatewayKind(kind) {
        let latest = documents.clone();
        for document in latest {
            let id = document["id"].as_str().expect("validated identity");
            for revision in 1..document["revision"].as_u64().expect("validated revision") {
                documents.push(read(port, kind, id, revision).await?);
            }
        }
    }
    documents.sort_by(|left, right| {
        left["id"]
            .as_str()
            .cmp(&right["id"].as_str())
            .then_with(|| right["revision"].as_u64().cmp(&left["revision"].as_u64()))
    });
    if history {
        return Ok(json!(documents));
    }
    let mut latest: BTreeMap<String, Value> = BTreeMap::new();
    for document in documents {
        let id = document["id"]
            .as_str()
            .expect("validated identity")
            .to_owned();
        latest.entry(id).or_insert(document);
    }
    Ok(json!(latest.into_values().collect::<Vec<_>>()))
}

pub async fn get(port: &ClientPort, kind: &str, id: &str, revision: Option<u64>) -> Result<Value> {
    if let Some(revision) = revision {
        return read(port, kind, id, revision).await;
    }
    let documents = revisions(port, kind).await?;
    let latest = |key: &str| {
        documents
            .iter()
            .filter(|value| value["id"] == key)
            .max_by_key(|value| value["revision"].as_u64())
    };
    if let Some(value) = latest(id) {
        return Ok(value.clone());
    }
    // Only the Host can confirm that a bare ID owns this alias.
    if kind == "recipes"
        && let Some(family) = id.strip_suffix("@root")
        && let Some(value) = latest(family)
    {
        return read(
            port,
            kind,
            id,
            value["revision"].as_u64().expect("validated revision"),
        )
        .await;
    }
    Err(Failure::new(
        "config.notFound",
        "Configuration does not exist",
    ))
}

// Keep the former research journal's payload and location so its unresolved intents recover here.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Publication {
    kind: String,
    expected: u64,
    body: Value,
}
impl Publication {
    fn matchesBody(&self, actual: &Value) -> bool {
        if self.body == *actual {
            return true;
        }
        crate::PromptLanguages::folded(&self.kind, &self.body).0
            == crate::PromptLanguages::folded(&self.kind, actual).0
    }

    async fn fromFile(port: &ClientPort, kind: &str, path: &str) -> Result<Self> {
        let mut body = Gateway::readConfiguration(path)?;
        if kind == "recipeFamilies" && body.get("revision").is_none() {
            let id = body["id"]
                .as_str()
                .ok_or_else(|| Failure::new("config.input", "Recipe family requires an id"))?;
            let current = match get(port, kind, id, None).await {
                Ok(saved) => {
                    if let Some(fields) = saved.as_object() {
                        let mut existing = fields.clone();
                        existing.remove("revision");
                        if body.as_object() == Some(&existing) {
                            return Ok(Self {
                                kind: kind.into(),
                                expected: saved["revision"].as_u64().expect("validated revision")
                                    - 1,
                                body: saved,
                            });
                        }
                    }
                    saved["revision"].as_u64().expect("validated revision")
                }
                Err(error) if error.code == "config.notFound" => 0,
                Err(error) => return Err(error),
            };
            body["revision"] = json!(
                current
                    .checked_add(1)
                    .ok_or_else(|| Failure::new("config.input", "Revision overflow"))?
            );
        }
        let expected = body["revision"]
            .as_u64()
            .and_then(|number| number.checked_sub(1))
            .ok_or_else(|| {
                Failure::new("config.input", "Configuration needs a positive revision")
            })?;
        Ok(Self {
            kind: kind.into(),
            expected,
            body,
        })
    }
}
impl SubmissionRequest for Publication {
    const SCHEMA: &'static str = "GatewayPublishRequest";
    const RECEIPT: &'static str = "GatewayConfiguration";
    fn command(&self, _session: String, key: String) -> Command {
        if gatewayKind(&self.kind) {
            Command::Gateway(GatewayCommand {
                operation: crate::Registry::GatewayOperation::ConfigurationsPublish,
                input: json!({"expectedRevision":self.expected,"operationId":key,"configuration":{"kind":self.kind,"value":self.body}}),
            })
        } else {
            Command::Config(ConfigCommand::Publish {
                kind: self.kind.clone(),
                expected: self.expected,
                body: self.body.clone(),
            })
        }
    }
    fn validateRequest(&self) -> Result<()> {
        checked(&self.kind, &self.body)?;
        if self.expected.checked_add(1) != self.body["revision"].as_u64() {
            return Err(Failure::new(
                "config.input",
                "Publication does not follow its expected revision",
            ));
        }
        Ok(())
    }
    fn customReceipt(&self, value: &Value, _session: &str) -> Result<bool> {
        let actual = if gatewayKind(&self.kind) {
            unwrapGateway(&self.kind, value.clone())?
        } else {
            value.clone()
        };
        if !self.matchesBody(&actual) {
            return Err(Failure::new(
                "config.revisionConflict",
                "Published content differs from the saved document",
            ));
        }
        Ok(true)
    }
}

fn journal(scope: &str, directory: &Path) -> Result<DurableSubmission<Publication>> {
    DurableSubmission::open(&directory.join("publication"), scope, "config")
}

pub fn pending(scope: &str) -> Result<Value> {
    pendingIn(scope, &stateDirectory()?.join("research"))
}

pub fn pendingIn(scope: &str, directory: &Path) -> Result<Value> {
    Ok(json!(journal(scope, directory)?.pending()?))
}

pub async fn publish(port: &ClientPort, scope: &str, file: Option<(&str, &str)>) -> Result<Value> {
    publishIn(port, scope, &stateDirectory()?.join("research"), file).await
}

pub async fn publishIn(
    port: &ClientPort,
    scope: &str,
    directory: &Path,
    file: Option<(&str, &str)>,
) -> Result<Value> {
    let store = journal(scope, directory)?;
    let pending = match file {
        Some((kind, path)) => {
            store.prepare(Publication::fromFile(port, kind, path).await?, None)?
        }
        None => store
            .pending()?
            .ok_or_else(|| Failure::new("submission.empty", "No pending configuration"))?,
    };
    let request = &pending.request;
    let id = request.body["id"].as_str().expect("validated identity");
    let revision = request.body["revision"]
        .as_u64()
        .expect("validated revision");
    match read(port, &request.kind, id, revision).await {
        Ok(value) => {
            store.confirmed()?;
            if !request.matchesBody(&value) {
                return Err(Failure::new(
                    "config.revisionConflict",
                    "The immutable revision contains another document",
                ));
            }
            Ok(value)
        }
        Err(error)
            if error.class == ArmillaryProtocol::FaultClass::NotFound
                || matches!(
                    error.code.as_str(),
                    "config.missing" | "config.notFound" | "gateway.notFound"
                ) =>
        {
            let response = store.submit(port, &pending).await?;
            if gatewayKind(&request.kind) {
                unwrapGateway(&request.kind, response)
            } else {
                Ok(response)
            }
        }
        Err(error) => Err(error),
    }
}
