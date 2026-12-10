use super::*;
use crate::Registry::GatewayOperation;
use ArmillaryProtocol::{LimitRequestBytes, ValidateDocument};

#[derive(Clone)]
pub struct GatewayCommand {
    pub operation: GatewayOperation,
    pub input: Value,
}
impl std::fmt::Debug for GatewayCommand {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GatewayCommand")
            .field("operation", &self.operation)
            .finish_non_exhaustive()
    }
}
impl GatewayCommand {
    pub(super) async fn remote(self, client: &Transport::Client) -> Result<Value> {
        let operation = self.operation;
        ValidateDocument(operation.request(), &self.input)
            .map_err(|_| Failure::new("request.invalid", "Invalid gateway request"))?;
        if serde_json::to_vec(&self.input)
            .map_err(|_| Failure::new("request.invalid", "Invalid gateway request"))?
            .len() as u64
            > LimitRequestBytes
        {
            return Err(Failure::new(
                "request.tooLarge",
                "Gateway request exceeds 1 MiB",
            ));
        }
        let meta = client.discover().await?;
        if !Feature::ModelGatewayManagement.providedBy(&meta)
            || (operation == GatewayOperation::CredentialsWrite
                && !Feature::ManagedModelCredentials.providedBy(&meta))
        {
            return Err(Failure::unsupported(
                "gateway.unsupported",
                "Host does not support this gateway operation",
            ));
        }
        let value = client
            .json(&operation.endpoint()?, Some(self.input.clone()), None, None)
            .await
            .map_err(|mut error| {
                if operation == GatewayOperation::CredentialsWrite {
                    error.details = "Credential write could not be confirmed".into();
                    error.params = Box::new(json!({}));
                }
                error
            })?;
        ValidateDocument(operation.response(), &value)
            .map_err(|_| Failure::new("protocol.invalid", "Invalid gateway response"))?;
        validateIdentity(operation, &self.input, &value)?;
        Ok(value)
    }
    #[cfg(feature = "embedded")]
    pub(super) async fn embedded(self, host: &ArmillaryHost::Host) -> ArmillaryHost::Result<Value> {
        host.gatewayOperation(super::OWNER, self.operation.name(), self.input)
            .await
    }
}
/// The revision a credential write expects when its request names none: the
/// Protocol leaves `expectedRevision` optional for a credential never written.
const UNWRITTEN_REVISION: u64 = 0;
/// The position before the first item of an identifier-ordered list: the
/// Protocol leaves `afterId` optional.
const FIRST_ID: &str = "";
/// The position before the first usage record: the Protocol leaves
/// `afterSequence` optional.
const FIRST_SEQUENCE: u64 = 0;
/// Whether a page of configurations answers the list request: its items are
/// of the requested kind and instance, ordered after the requested position,
/// within the requested limit, and a next position is named only by a full page.
fn listAgrees(operation: GatewayOperation, input: &Value, value: &Value) -> Result<bool> {
    let limit = crate::Wire::number(input, "limit")?;
    let items = crate::Wire::items(value, "items")?;
    let kind = if operation == GatewayOperation::RostersList {
        json!(ConfigurationKind::Bindings.name())
    } else {
        input["kind"].clone()
    };
    let mut previous = input["afterId"].as_str().unwrap_or(FIRST_ID);
    for item in items {
        let id = crate::Wire::text(&item["value"], "id")?;
        if id <= previous
            || item["kind"] != kind
            || input
                .get("instance")
                .is_some_and(|instance| &item["value"]["instance"] != instance)
        {
            return Ok(false);
        }
        previous = id;
    }
    Ok(items.len() as u64 <= limit
        && value
            .get("nextId")
            .is_none_or(|next| next.as_str() == Some(previous) && items.len() as u64 == limit))
}
/// Whether a page of usage records answers the query: its records are
/// consistent, ordered after the requested position, inside the requested
/// period and filters, within the requested limit, and a next position is
/// named only by a full page.
fn usageAgrees(input: &Value, value: &Value) -> Result<bool> {
    let limit = crate::Wire::number(input, "limit")?;
    let from = crate::Wire::number(input, "fromUnixMs")?;
    let until = crate::Wire::number(input, "untilUnixMs")?;
    let items = crate::Wire::items(value, "items")?;
    let mut previous = input["afterSequence"].as_u64().unwrap_or(FIRST_SEQUENCE);
    for item in items {
        let sequence = crate::Wire::number(item, "sequence")?;
        let time = crate::Wire::number(&item["attempt"], "createdAtUnixMs")?;
        let decision = &item["attempt"]["decision"];
        let agrees = sequence > previous
            && item["call"]["callId"] == item["attempt"]["callId"]
            && item["call"]["callId"] == decision["callId"]
            && item["attempt"]["attemptId"] == decision["attemptId"]
            && item["call"]["consumer"] == decision["consumer"]
            && time >= from
            && time < until
            && input
                .get("instanceId")
                .is_none_or(|id| &decision["target"]["instance"]["id"] == id)
            && input
                .get("consumer")
                .is_none_or(|id| &item["call"]["consumer"] == id)
            && input
                .get("callId")
                .is_none_or(|id| &item["call"]["callId"] == id)
            && input
                .get("state")
                .is_none_or(|state| &item["attempt"]["state"] == state);
        if !agrees {
            return Ok(false);
        }
        previous = sequence;
    }
    Ok(items.len() as u64 <= limit
        && value
            .get("nextSequence")
            .is_none_or(|next| next.as_u64() == Some(previous) && items.len() as u64 == limit))
}
pub fn validateIdentity(operation: GatewayOperation, input: &Value, value: &Value) -> Result<()> {
    let agrees = match operation {
        GatewayOperation::CredentialsStatus => value["secretRef"] == input["secretRef"],
        GatewayOperation::CredentialsWrite => {
            value["secretRef"] == input["secretRef"]
                && value["operationId"] == input["operationId"]
                && value["status"]["secretRef"] == input["secretRef"]
                && value["appliedRevision"].as_u64()
                    == input["expectedRevision"]
                        .as_u64()
                        .unwrap_or(UNWRITTEN_REVISION)
                        .checked_add(1)
        }
        GatewayOperation::InstancesStatus
        | GatewayOperation::InstancesProbe
        | GatewayOperation::HealthRead => value["instance"] == input["instance"],
        GatewayOperation::CatalogRead | GatewayOperation::ConfigurationsRead => {
            value["kind"] == input["kind"]
                && value["value"]["id"] == input["reference"]["id"]
                && value["value"]["revision"] == input["reference"]["revision"]
        }
        GatewayOperation::CatalogPublish | GatewayOperation::ConfigurationsPublish => {
            value == &input["configuration"]
        }
        GatewayOperation::CatalogList
        | GatewayOperation::ConfigurationsList
        | GatewayOperation::RostersList => listAgrees(operation, input, value)?,
        GatewayOperation::UsageQuery => usageAgrees(input, value)?,
    };
    if agrees {
        Ok(())
    } else {
        Err(Failure::new(
            "protocol.identity",
            "Gateway response belongs to another selection",
        ))
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn usagePagesPreserveAttemptOwnershipAndFilterIdentity() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../testdata/gateway-usage.json")).unwrap();
        ValidateDocument("GatewayUsagePage", &fixture).unwrap();
        let input = json!({"fromUnixMs":1794182400000_u64,"untilUnixMs":1794268800000_u64,"limit":1,"instanceId":"accountA","consumer":"deferent.generate","callId":"call-evidence","state":"uncertain"});
        validateIdentity(GatewayOperation::UsageQuery, &input, &fixture).unwrap();
        for path in [
            "/items/0/attempt/callId",
            "/items/0/attempt/decision/callId",
            "/items/0/attempt/decision/attemptId",
            "/items/0/attempt/decision/consumer",
            "/items/0/attempt/decision/target/instance/id",
        ] {
            let mut wrong = fixture.clone();
            *wrong.pointer_mut(path).unwrap() = json!("foreign");
            assert_eq!(
                validateIdentity(GatewayOperation::UsageQuery, &input, &wrong)
                    .unwrap_err()
                    .code,
                "protocol.identity"
            );
        }
    }
    #[test]
    fn usageAndListPagesWithoutTheirRequiredPositionsAreProtocolFaults() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../testdata/gateway-usage.json")).unwrap();
        let input =
            json!({"fromUnixMs":1794182400000_u64,"untilUnixMs":1794268800000_u64,"limit":1});
        validateIdentity(GatewayOperation::UsageQuery, &input, &fixture).unwrap();
        let invalid = |input: &Value, value: &Value| {
            validateIdentity(GatewayOperation::UsageQuery, input, value)
                .unwrap_err()
                .code
        };
        for path in ["/items/0/sequence", "/items/0/attempt/createdAtUnixMs"] {
            let (parent, member) = path.rsplit_once('/').unwrap();
            let mut wrong = fixture.clone();
            wrong
                .pointer_mut(parent)
                .unwrap()
                .as_object_mut()
                .unwrap()
                .remove(member);
            assert_eq!(invalid(&input, &wrong), "protocol.invalid", "{path}");
        }
        for member in ["limit", "fromUnixMs", "untilUnixMs"] {
            let mut request = input.clone();
            request.as_object_mut().unwrap().remove(member);
            assert_eq!(invalid(&request, &fixture), "protocol.invalid", "{member}");
        }
        let list = json!({"kind":"routes","limit":2});
        let page = json!({"items":[{"kind":"routes","value":{"id":"a"}},{"kind":"routes","value":{"id":"b"}}]});
        validateIdentity(GatewayOperation::ConfigurationsList, &list, &page).unwrap();
        let unnamed = json!({"items":[{"kind":"routes","value":{}}]});
        assert_eq!(
            validateIdentity(GatewayOperation::ConfigurationsList, &list, &unnamed)
                .unwrap_err()
                .code,
            "protocol.invalid"
        );
        let unordered = json!({"items":[{"kind":"routes","value":{"id":"b"}},{"kind":"routes","value":{"id":"a"}}]});
        assert_eq!(
            validateIdentity(GatewayOperation::ConfigurationsList, &list, &unordered)
                .unwrap_err()
                .code,
            "protocol.identity"
        );
    }
    #[test]
    fn credentialPayloadIsRedactedAndForeignReceiptsAreRejected() {
        let command = GatewayCommand {
            operation: GatewayOperation::CredentialsWrite,
            input: json!({"secretRef":"managed:a","operationId":"op","value":"never-in-debug","expectedRevision":2}),
        };
        assert!(!format!("{:?}", Command::Gateway(command.clone())).contains("never-in-debug"));
        let good = json!({"secretRef":"managed:a","operationId":"op","appliedRevision":3,"status":{"secretRef":"managed:a"}});
        validateIdentity(command.operation, &command.input, &good).unwrap();
        let mut wrong = good.clone();
        wrong["operationId"] = json!("other");
        assert!(validateIdentity(command.operation, &command.input, &wrong).is_err());
        let mut wrong = good;
        wrong["appliedRevision"] = json!(4);
        assert!(validateIdentity(command.operation, &command.input, &wrong).is_err());
    }
}
