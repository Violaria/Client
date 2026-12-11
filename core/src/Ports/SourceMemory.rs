use super::*;
use crate::Registry::MemoryOperation;
use ArmillaryProtocol::{LimitMemoryRequestBytes, ValidateDocument};

#[derive(Clone, Debug)]
pub struct SourceMemoryCommand {
    pub Operation: MemoryOperation,
    pub Input: Value,
}
impl SourceMemoryCommand {
    pub(super) async fn Remote(self, Client: &Transport::Client) -> Result<Value> {
        let Operation = self.Operation;
        ValidateDocument(Operation.Request(), &self.Input)
            .map_err(|Error| Failure::New("Request.Invalid", Error))?;
        if serde_json::to_vec(&self.Input)
            .map_err(|Error| Failure::New("Request.Invalid", Error.to_string()))?
            .len() as u64
            > LimitMemoryRequestBytes
        {
            return Err(Failure::New(
                "Request.TooLarge",
                "Memory request exceeds 16 MiB",
            ));
        }
        let Meta = Client.Discover().await?;
        if !Feature::SourceBackedMemory.ProvidedBy(&Meta)
            || (Operation.Federates() && !Feature::SourceMemoryFederation.ProvidedBy(&Meta))
        {
            return Err(Failure::Unsupported(
                "Memory.Unsupported",
                "Host does not support source-backed memory",
            ));
        }
        let Value = Client
            .Json(&Operation.Endpoint()?, Some(self.Input.clone()), None, None)
            .await?;
        ValidateDocument(Operation.Response(), &Value)
            .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
        ValidateIdentity(Operation, &self.Input, &Value, &Meta.ServerInstanceId)?;
        Ok(Value)
    }
    #[cfg(feature = "embedded")]
    pub(super) async fn Embedded(self, Host: &ArmillaryHost::Host) -> ArmillaryHost::Result<Value> {
        Host.MemoryOperation(LocalOwner, self.Operation.Name(), self.Input)
            .await
    }
}

fn ValidateIdentity(
    Operation: MemoryOperation,
    Input: &Value,
    Value: &Value,
    Authority: &str,
) -> Result<()> {
    fn Walk(Value: &Value, Authority: &str) -> bool {
        match Value {
            Value::Object(Object) => {
                if let Some(Space) = Object.get("Space")
                    && Space.get("Authority").is_some()
                    && Space["Authority"] != Authority
                {
                    return false;
                }
                Object.values().all(|Value| Walk(Value, Authority))
            }
            Value::Array(Items) => Items.iter().all(|Value| Walk(Value, Authority)),
            _ => true,
        }
    }
    let Agrees = match Operation {
        MemoryOperation::SourcesImport | MemoryOperation::SourcesDelete => {
            Value["Source"]["SourceId"] == Input["Source"]["SourceId"]
        }
        MemoryOperation::SourcesRead => {
            Value.get("Document").is_none()
                || Value["Document"]["Version"]["Source"] == Input["Source"]
        }
        MemoryOperation::CitationsRead => {
            Value.get("Evidence").is_none()
                || Value["Evidence"]["Citation"] == Input["Read"]["Citation"]
        }
        MemoryOperation::QueriesStatus => Value["Id"] == Input["QueryId"],
        MemoryOperation::QueriesPage => Value["Receipt"]["Id"] == Input["Page"]["QueryId"],
        MemoryOperation::QueriesRetry
        | MemoryOperation::QueriesCancel
        | MemoryOperation::CapturesRetry
        | MemoryOperation::CapturesCancel
        | MemoryOperation::IndexesRetry
        | MemoryOperation::IndexesCancel => Value["Id"] == Input["Lease"]["Id"],
        MemoryOperation::Backfill => {
            Value["OperationId"] == Input["Backfill"]["OperationId"]
                && Value["SessionId"] == Input["Backfill"]["SessionId"]
        }
        _ => true,
    };
    fn GrantAgrees(Value: &Value, Input: &Value, Authority: &str) -> bool {
        Value["Archive"] == Input["Archive"]
            && Value["WorkspaceId"] == Input["WorkspaceId"]
            && match Value["Definition"]["Kind"].as_str() {
                Some("Export") => Value["Definition"]["SourceSpace"]["Authority"] == Authority,
                Some("Receive") => {
                    Value["Definition"]["DestinationSpace"]["Authority"] == Authority
                }
                _ => false,
            }
    }
    let AuthorityAgrees = match Operation {
        MemoryOperation::FederationIdentity => Value["Authority"] == Authority,
        MemoryOperation::FederationGrantsCreate => {
            GrantAgrees(Value, Input, Authority) && Value["Definition"] == Input["Grant"]
        }
        MemoryOperation::FederationGrantsStatus | MemoryOperation::FederationGrantsRevoke => {
            GrantAgrees(Value, Input, Authority) && Value["Id"] == Input["GrantId"]
        }
        MemoryOperation::FederationGrantsList => {
            Value["Space"]["Authority"] == Authority
                && Value["Items"].as_array().is_some_and(|Items| {
                    Items
                        .iter()
                        .all(|Grant| GrantAgrees(Grant, Input, Authority))
                })
        }
        MemoryOperation::FederationExport => {
            let Payload = &Value["Payload"];
            Value["Identity"]["Authority"] == Authority
                && Payload["SourceSpace"]["Authority"] == Authority
                && Payload["ExportId"] == Input["GrantId"]
                && Payload["Records"].as_array().is_some_and(|Items| {
                    Items.iter().all(|Record| {
                        let Source = if Record["Kind"] == "Active" {
                            &Record["Document"]["Version"]["Source"]
                        } else {
                            &Record["Source"]
                        };
                        Source["Space"] == Payload["SourceSpace"]
                    })
                })
        }
        MemoryOperation::FederationReceive => {
            let Payload = &Input["Packet"]["Payload"];
            Value["GrantId"] == Payload["GrantId"]
                && Value["ExportId"] == Payload["ExportId"]
                && Value["Sequence"] == Payload["Sequence"]
                && Value["Mode"] == Payload["Mode"]
                && Payload["DestinationSpace"]["Authority"] == Authority
                && Value["Items"].as_array().is_some_and(|Items| {
                    Items.iter().all(|Item| {
                        Item["Origin"]["Space"] == Payload["SourceSpace"]
                            && Item
                                .get("Source")
                                .is_none_or(|Source| Source["Space"] == Payload["DestinationSpace"])
                    })
                })
        }
        _ => Walk(Value, Authority),
    };
    if !Agrees || !AuthorityAgrees {
        return Err(Failure::New(
            "Protocol.Invalid",
            "Memory response belongs to another source, operation or authority",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn DifferentAuthoritiesAndCrossQueryPagesAreRejected() {
        let Input = json!({"Page":{"QueryId":"q"}});
        let mut Value =
            json!({"Receipt":{"Id":"q","Space":{"Authority":"host-a","SpaceId":"p"}},"Items":[]});
        assert!(ValidateIdentity(MemoryOperation::QueriesPage, &Input, &Value, "host-a").is_ok());
        assert!(ValidateIdentity(MemoryOperation::QueriesPage, &Input, &Value, "host-b").is_err());
        Value["Receipt"]["Id"] = json!("other");
        assert!(ValidateIdentity(MemoryOperation::QueriesPage, &Input, &Value, "host-a").is_err());
    }

    #[test]
    fn BilateralReceiptAllowsExplicitForeignOriginButRejectsAnotherTarget() {
        let Input = json!({"Packet":{"Payload":{"GrantId":"g","ExportId":"e","Sequence":1,"Mode":"Durable","SourceSpace":{"Authority":"local","SpaceId":"Personal"},"DestinationSpace":{"Authority":"server","SpaceId":"Project"}}}});
        let Value = json!({"GrantId":"g","ExportId":"e","Sequence":1,"Mode":"Durable","Items":[{"Origin":{"Space":Input["Packet"]["Payload"]["SourceSpace"]},"Source":{"Space":Input["Packet"]["Payload"]["DestinationSpace"]}}]});
        assert!(
            ValidateIdentity(MemoryOperation::FederationReceive, &Input, &Value, "Server").is_ok()
        );
        assert!(
            ValidateIdentity(MemoryOperation::FederationReceive, &Input, &Value, "Other").is_err()
        );
        let mut Wrong = Value.clone();
        Wrong["Items"][0]["Source"]["Space"]["SpaceId"] = json!("unapproved");
        assert!(
            ValidateIdentity(MemoryOperation::FederationReceive, &Input, &Wrong, "Server").is_err()
        );
        Wrong = Value.clone();
        Wrong["ExportId"] = json!("different-export");
        assert!(
            ValidateIdentity(MemoryOperation::FederationReceive, &Input, &Wrong, "Server").is_err()
        );
    }

    #[cfg(feature = "embedded")]
    #[tokio::test]
    async fn EmbeddedPortImportsAndReadsWithoutAServerOrModel() {
        let Dir = tempfile::tempdir().unwrap();
        let Config=serde_json::from_value(json!({"DataDir":Dir.path().join("data"),"Workspaces":{"w":Dir.path()},"readDescription":"Read workspace text."})).unwrap();
        let Host = ArmillaryHost::Host::Open(Config, ArmillaryHost::HostExtensions::default())
            .await
            .unwrap();
        Host.PublishConfig(super::LocalOwner, "MemoryArchives",0,json!({"Id":"archive","Identity":{"Authority":Host.HostId,"SpaceId":"Project"},"Revision":1,"Scope":{"Kind":"Project","Key":"p"},"WorkspaceIds":["w"],"MaxSourceBytes":4096,"MaxTotalBytes":65536,"MaxVersions":100})).await.unwrap();
        let Port = ClientPort::Embedded(Host);
        let Base = json!({"Archive":{"Id":"archive","Revision":1},"WorkspaceId":"w"});
        let mut Input = Base.clone();
        Input["Source"] = json!({"OperationId":"Import","SourceId":"note","ExpectedRevision":0,"Actor":"User","Provenance":{"Kind":"Document","RecordId":"note"},"MediaType":"text/plain","Content":"端口 7315"});
        let Version = Port
            .Request(Command::SourceMemory(SourceMemoryCommand {
                Operation: MemoryOperation::SourcesImport,
                Input,
            }))
            .await
            .unwrap();
        let mut Read = Base;
        Read["Source"] = Version["Source"].clone();
        let Document = Port
            .Request(Command::SourceMemory(SourceMemoryCommand {
                Operation: MemoryOperation::SourcesRead,
                Input: Read,
            }))
            .await
            .unwrap();
        assert_eq!(Document["Document"]["Content"], "端口 7315");
        Port.Shutdown().await;
    }
}
