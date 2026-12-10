use super::*;
use crate::Registry::MemoryOperation;
use ArmillaryProtocol::{LimitMemoryRequestBytes, ValidateDocument};

#[derive(Clone, Debug)]
pub struct SourceMemoryCommand {
    pub operation: MemoryOperation,
    pub input: Value,
}
impl SourceMemoryCommand {
    pub(super) async fn remote(self, client: &Transport::Client) -> Result<Value> {
        let operation = self.operation;
        ValidateDocument(operation.request(), &self.input)
            .map_err(|error| Failure::new("request.invalid", error))?;
        if serde_json::to_vec(&self.input)
            .map_err(|error| Failure::new("request.invalid", error.to_string()))?
            .len() as u64
            > LimitMemoryRequestBytes
        {
            return Err(Failure::new(
                "request.tooLarge",
                "Memory request exceeds 16 MiB",
            ));
        }
        let meta = client.discover().await?;
        if !Feature::SourceBackedMemory.providedBy(&meta)
            || (operation.federates() && !Feature::SourceMemoryFederation.providedBy(&meta))
        {
            return Err(Failure::unsupported(
                "memory.unsupported",
                "Host does not support source-backed memory",
            ));
        }
        let value = client
            .json(&operation.endpoint()?, Some(self.input.clone()), None, None)
            .await?;
        ValidateDocument(operation.response(), &value)
            .map_err(|error| Failure::new("protocol.invalid", error))?;
        validateIdentity(operation, &self.input, &value, &meta.serverInstanceId)?;
        Ok(value)
    }
    #[cfg(feature = "embedded")]
    pub(super) async fn embedded(self, host: &ArmillaryHost::Host) -> ArmillaryHost::Result<Value> {
        host.memoryOperation(OWNER, self.operation.name(), self.input)
            .await
    }
}

fn validateIdentity(
    operation: MemoryOperation,
    input: &Value,
    value: &Value,
    authority: &str,
) -> Result<()> {
    fn walk(value: &Value, authority: &str) -> bool {
        match value {
            Value::Object(object) => {
                if let Some(space) = object.get("space")
                    && space.get("authority").is_some()
                    && space["authority"] != authority
                {
                    return false;
                }
                object.values().all(|value| walk(value, authority))
            }
            Value::Array(items) => items.iter().all(|value| walk(value, authority)),
            _ => true,
        }
    }
    let agrees = match operation {
        MemoryOperation::SourcesImport | MemoryOperation::SourcesDelete => {
            value["source"]["sourceId"] == input["source"]["sourceId"]
        }
        MemoryOperation::SourcesRead => {
            value.get("document").is_none()
                || value["document"]["version"]["source"] == input["source"]
        }
        MemoryOperation::CitationsRead => {
            value.get("evidence").is_none()
                || value["evidence"]["citation"] == input["read"]["citation"]
        }
        MemoryOperation::QueriesStatus => value["id"] == input["queryId"],
        MemoryOperation::QueriesPage => value["receipt"]["id"] == input["page"]["queryId"],
        MemoryOperation::QueriesRetry
        | MemoryOperation::QueriesCancel
        | MemoryOperation::CapturesRetry
        | MemoryOperation::CapturesCancel
        | MemoryOperation::IndexesRetry
        | MemoryOperation::IndexesCancel => value["id"] == input["lease"]["id"],
        MemoryOperation::Backfill => {
            value["operationId"] == input["backfill"]["operationId"]
                && value["sessionId"] == input["backfill"]["sessionId"]
        }
        _ => true,
    };
    fn grantAgrees(value: &Value, input: &Value, authority: &str) -> bool {
        value["archive"] == input["archive"]
            && value["workspaceId"] == input["workspaceId"]
            && match value["definition"]["kind"].as_str() {
                Some("export") => value["definition"]["sourceSpace"]["authority"] == authority,
                Some("receive") => {
                    value["definition"]["destinationSpace"]["authority"] == authority
                }
                _ => false,
            }
    }
    let authorityAgrees = match operation {
        MemoryOperation::FederationIdentity => value["authority"] == authority,
        MemoryOperation::FederationGrantsCreate => {
            grantAgrees(value, input, authority) && value["definition"] == input["grant"]
        }
        MemoryOperation::FederationGrantsStatus | MemoryOperation::FederationGrantsRevoke => {
            grantAgrees(value, input, authority) && value["id"] == input["grantId"]
        }
        MemoryOperation::FederationGrantsList => {
            value["space"]["authority"] == authority
                && value["items"].as_array().is_some_and(|items| {
                    items
                        .iter()
                        .all(|grant| grantAgrees(grant, input, authority))
                })
        }
        MemoryOperation::FederationExport => {
            let payload = &value["payload"];
            value["identity"]["authority"] == authority
                && payload["sourceSpace"]["authority"] == authority
                && payload["exportId"] == input["grantId"]
                && payload["records"].as_array().is_some_and(|items| {
                    items.iter().all(|record| {
                        let source = if record["kind"] == "active" {
                            &record["document"]["version"]["source"]
                        } else {
                            &record["source"]
                        };
                        source["space"] == payload["sourceSpace"]
                    })
                })
        }
        MemoryOperation::FederationReceive => {
            let payload = &input["packet"]["payload"];
            value["grantId"] == payload["grantId"]
                && value["exportId"] == payload["exportId"]
                && value["sequence"] == payload["sequence"]
                && value["mode"] == payload["mode"]
                && payload["destinationSpace"]["authority"] == authority
                && value["items"].as_array().is_some_and(|items| {
                    items.iter().all(|item| {
                        item["origin"]["space"] == payload["sourceSpace"]
                            && item
                                .get("source")
                                .is_none_or(|source| source["space"] == payload["destinationSpace"])
                    })
                })
        }
        _ => walk(value, authority),
    };
    if !agrees || !authorityAgrees {
        return Err(Failure::new(
            "protocol.invalid",
            "Memory response belongs to another source, operation or authority",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn differentAuthoritiesAndCrossQueryPagesAreRejected() {
        let input = json!({"page":{"queryId":"q"}});
        let mut value =
            json!({"receipt":{"id":"q","space":{"authority":"host-a","spaceId":"p"}},"items":[]});
        assert!(validateIdentity(MemoryOperation::QueriesPage, &input, &value, "host-a").is_ok());
        assert!(validateIdentity(MemoryOperation::QueriesPage, &input, &value, "host-b").is_err());
        value["receipt"]["id"] = json!("other");
        assert!(validateIdentity(MemoryOperation::QueriesPage, &input, &value, "host-a").is_err());
    }

    #[test]
    fn bilateralReceiptAllowsExplicitForeignOriginButRejectsAnotherTarget() {
        let input = json!({"packet":{"payload":{"grantId":"g","exportId":"e","sequence":1,"mode":"durable","sourceSpace":{"authority":"local","spaceId":"personal"},"destinationSpace":{"authority":"server","spaceId":"project"}}}});
        let value = json!({"grantId":"g","exportId":"e","sequence":1,"mode":"durable","items":[{"origin":{"space":input["packet"]["payload"]["sourceSpace"]},"source":{"space":input["packet"]["payload"]["destinationSpace"]}}]});
        assert!(
            validateIdentity(MemoryOperation::FederationReceive, &input, &value, "server").is_ok()
        );
        assert!(
            validateIdentity(MemoryOperation::FederationReceive, &input, &value, "other").is_err()
        );
        let mut wrong = value.clone();
        wrong["items"][0]["source"]["space"]["spaceId"] = json!("unapproved");
        assert!(
            validateIdentity(MemoryOperation::FederationReceive, &input, &wrong, "server").is_err()
        );
        wrong = value.clone();
        wrong["exportId"] = json!("different-export");
        assert!(
            validateIdentity(MemoryOperation::FederationReceive, &input, &wrong, "server").is_err()
        );
    }

    #[cfg(feature = "embedded")]
    #[tokio::test]
    async fn embeddedPortImportsAndReadsWithoutAServerOrModel() {
        let dir = tempfile::tempdir().unwrap();
        let config=serde_json::from_value(json!({"dataDir":dir.path().join("data"),"workspaces":{"w":dir.path()},"readDescription":"Read workspace text."})).unwrap();
        let host = ArmillaryHost::Host::open(config, ArmillaryHost::HostExtensions::default())
            .await
            .unwrap();
        host.publishConfig(super::OWNER, "memoryArchives",0,json!({"id":"archive","identity":{"authority":host.hostId,"spaceId":"project"},"revision":1,"scope":{"kind":"project","key":"p"},"workspaceIds":["w"],"maxSourceBytes":4096,"maxTotalBytes":65536,"maxVersions":100})).await.unwrap();
        let port = ClientPort::Embedded(host);
        let base = json!({"archive":{"id":"archive","revision":1},"workspaceId":"w"});
        let mut input = base.clone();
        input["source"] = json!({"operationId":"import","sourceId":"note","expectedRevision":0,"actor":"user","provenance":{"kind":"document","recordId":"note"},"mediaType":"text/plain","content":"端口 7315"});
        let version = port
            .request(Command::SourceMemory(SourceMemoryCommand {
                operation: MemoryOperation::SourcesImport,
                input,
            }))
            .await
            .unwrap();
        let mut read = base;
        read["source"] = version["source"].clone();
        let document = port
            .request(Command::SourceMemory(SourceMemoryCommand {
                operation: MemoryOperation::SourcesRead,
                input: read,
            }))
            .await
            .unwrap();
        assert_eq!(document["document"]["content"], "端口 7315");
        port.shutdown().await;
    }
}
