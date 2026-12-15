use super::*;
use crate::Registry::GatewayOperation;
use ArmillaryProtocol::{LimitRequestBytes, ValidateDocument};

#[derive(Clone)]
pub struct GatewayCommand {
    pub Operation: GatewayOperation,
    pub Input: Value,
}
impl std::fmt::Debug for GatewayCommand {
    fn fmt(&self, Formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        Formatter
            .debug_struct("GatewayCommand")
            .field("Operation", &self.Operation)
            .finish_non_exhaustive()
    }
}
impl GatewayCommand {
    pub(super) async fn Remote(self, Client: &Transport::Client) -> Result<Value> {
        let Operation = self.Operation;
        ValidateDocument(Operation.Request(), &self.Input)
            .map_err(|_| Failure::New("Request.Invalid", "Invalid gateway request"))?;
        if serde_json::to_vec(&self.Input)
            .map_err(|_| Failure::New("Request.Invalid", "Invalid gateway request"))?
            .len() as u64
            > LimitRequestBytes
        {
            return Err(Failure::New(
                "Request.TooLarge",
                "Gateway request exceeds 1 MiB",
            ));
        }
        let Meta = Client.Discover().await?;
        if !Feature::ModelGatewayManagement.ProvidedBy(&Meta)
            || (Operation == GatewayOperation::CredentialsWrite
                && !Feature::ManagedModelCredentials.ProvidedBy(&Meta))
        {
            return Err(Failure::Unsupported(
                "Gateway.Unsupported",
                "Host does not support this gateway operation",
            ));
        }
        let Value = Client
            .Json(&Operation.Endpoint()?, Some(self.Input.clone()), None, None)
            .await
            .map_err(|mut Error| {
                if Operation == GatewayOperation::CredentialsWrite {
                    Error.Details = "Credential write could not be confirmed".into();
                    Error.Params = Box::new(json!({}));
                }
                Error
            })?;
        ValidateDocument(Operation.Response(), &Value)
            .map_err(|_| Failure::New("Protocol.Invalid", "Invalid gateway response"))?;
        ValidateIdentity(Operation, &self.Input, &Value)?;
        Ok(Value)
    }
}
/// The revision a credential write expects when its request names none: the
/// Protocol leaves `expectedRevision` optional for a credential never written.
const UnwrittenRevision: u64 = 0;
/// The position before the first item of an identifier-ordered list: the
/// Protocol leaves `afterId` optional.
const FirstId: &str = "";
/// The position before the first usage record: the Protocol leaves
/// `afterSequence` optional.
const FirstSequence: u64 = 0;
/// Whether a page of configurations answers the list request: its items are
/// of the requested kind and instance, ordered after the requested position,
/// within the requested limit, and a next position is named only by a full page.
fn ListAgrees(Operation: GatewayOperation, Input: &Value, Value: &Value) -> Result<bool> {
    let Limit = crate::Wire::Number(Input, "Limit")?;
    let Items = crate::Wire::Items(Value, "Items")?;
    let Kind = if Operation == GatewayOperation::RostersList {
        json!(ConfigurationKind::Bindings.Name())
    } else {
        Input["Kind"].clone()
    };
    let mut Previous = Input["AfterId"].as_str().unwrap_or(FirstId);
    for Item in Items {
        let Id = crate::Wire::Text(&Item["Value"], "Id")?;
        if Id <= Previous
            || Item["Kind"] != Kind
            || Input
                .get("Instance")
                .is_some_and(|Instance| &Item["Value"]["Instance"] != Instance)
        {
            return Ok(false);
        }
        Previous = Id;
    }
    Ok(Items.len() as u64 <= Limit
        && Value
            .get("NextId")
            .is_none_or(|Next| Next.as_str() == Some(Previous) && Items.len() as u64 == Limit))
}
/// Whether a page of usage records answers the query: its records are
/// consistent, ordered after the requested position, inside the requested
/// period and filters, within the requested limit, and a next position is
/// named only by a full page.
fn UsageAgrees(Input: &Value, Value: &Value) -> Result<bool> {
    let Limit = crate::Wire::Number(Input, "Limit")?;
    let From = crate::Wire::Number(Input, "FromUnixMs")?;
    let Until = crate::Wire::Number(Input, "UntilUnixMs")?;
    let Items = crate::Wire::Items(Value, "Items")?;
    let mut Previous = Input["AfterSequence"].as_u64().unwrap_or(FirstSequence);
    for Item in Items {
        let Sequence = crate::Wire::Number(Item, "Sequence")?;
        let Time = crate::Wire::Number(&Item["Attempt"], "CreatedAtUnixMs")?;
        let Decision = &Item["Attempt"]["Decision"];
        let Agrees = Sequence > Previous
            && Item["Call"]["CallId"] == Item["Attempt"]["CallId"]
            && Item["Call"]["CallId"] == Decision["CallId"]
            && Item["Attempt"]["AttemptId"] == Decision["AttemptId"]
            && Item["Call"]["Consumer"] == Decision["Consumer"]
            && Time >= From
            && Time < Until
            && Input
                .get("InstanceId")
                .is_none_or(|Id| &Decision["Target"]["Instance"]["Id"] == Id)
            && Input
                .get("Consumer")
                .is_none_or(|Id| &Item["Call"]["Consumer"] == Id)
            && Input
                .get("CallId")
                .is_none_or(|Id| &Item["Call"]["CallId"] == Id)
            && Input
                .get("State")
                .is_none_or(|State| &Item["Attempt"]["State"] == State);
        if !Agrees {
            return Ok(false);
        }
        Previous = Sequence;
    }
    Ok(Items.len() as u64 <= Limit
        && Value
            .get("NextSequence")
            .is_none_or(|Next| Next.as_u64() == Some(Previous) && Items.len() as u64 == Limit))
}
pub fn ValidateIdentity(Operation: GatewayOperation, Input: &Value, Value: &Value) -> Result<()> {
    let Agrees = match Operation {
        GatewayOperation::ModelsChange => {
            Value["Target"]["Id"] == Input["Target"]
                && Input
                    .get("ProviderModel")
                    .is_none_or(|Model| Model == &Value["Target"]["ProviderModel"])
                && match Input.get("Confirm") {
                    None => Value["Applied"] == false,
                    Some(Digest) => {
                        Value["Applied"] == true
                            && &Value["Digest"] == Digest
                            && Value.get("CostIssue").is_none()
                    }
                }
        }
        GatewayOperation::CredentialsStatus => Value["SecretRef"] == Input["SecretRef"],
        GatewayOperation::CredentialsWrite => {
            Value["SecretRef"] == Input["SecretRef"]
                && Value["OperationId"] == Input["OperationId"]
                && Value["Status"]["SecretRef"] == Input["SecretRef"]
                && Value["AppliedRevision"].as_u64()
                    == Input["ExpectedRevision"]
                        .as_u64()
                        .unwrap_or(UnwrittenRevision)
                        .checked_add(1)
        }
        GatewayOperation::InstancesStatus
        | GatewayOperation::InstancesProbe
        | GatewayOperation::HealthRead => Value["Instance"] == Input["Instance"],
        GatewayOperation::CatalogRead | GatewayOperation::ConfigurationsRead => {
            Value["Kind"] == Input["Kind"]
                && Value["Value"]["Id"] == Input["Reference"]["Id"]
                && Value["Value"]["Revision"] == Input["Reference"]["Revision"]
        }
        GatewayOperation::CatalogPublish | GatewayOperation::ConfigurationsPublish => {
            Value == &Input["Configuration"]
        }
        GatewayOperation::CatalogList
        | GatewayOperation::ConfigurationsList
        | GatewayOperation::RostersList => ListAgrees(Operation, Input, Value)?,
        GatewayOperation::RatesList => {
            let Count = crate::Wire::Items(Value, "Items")?.len() as u64;
            let Offset = crate::Wire::Number(Input, "Offset")?;
            Count <= crate::Wire::Number(Input, "Limit")?
                && Value
                    .get("Next")
                    .is_none_or(|Next| Count > 0 && Next.as_u64() == Offset.checked_add(Count))
        }
        GatewayOperation::UsageQuery => UsageAgrees(Input, Value)?,
        GatewayOperation::PriceBooksRead => Input["Provider"] == Value["Provider"],
        GatewayOperation::PriceBooksQuote
        | GatewayOperation::BillingReview
        | GatewayOperation::BillingReestimate => &Value["Request"] == Input,
        // Read returns the singleton Host settings, without a selector.
        GatewayOperation::BillingRead => true,
        GatewayOperation::BillingPublish => Value == Input,
        GatewayOperation::BillingExchange | GatewayOperation::BillingSubscribe => {
            Value["Kind"] == "ExchangeRates"
                && Value["From"] == Input["From"]
                && Value["To"] == Input["To"]
        }
    };
    if Agrees {
        Ok(())
    } else {
        Err(Failure::New(
            "Protocol.Identity",
            "Gateway response belongs to another selection",
        ))
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn RatePagesMustAdvanceFromTheRequestedOffset() {
        let Input = json!({"Limit":1,"Offset":4});
        let Check = |Page: Value| ValidateIdentity(GatewayOperation::RatesList, &Input, &Page);
        Check(json!({"Items":[{}],"Next":5})).unwrap();
        assert!(Check(json!({"Items":[{}],"Next":4})).is_err());
        assert!(Check(json!({"Items":[],"Next":4})).is_err());
        assert!(Check(json!({"Items":[{},{}]})).is_err());
    }
    #[test]
    fn PricingReceiptsAreBoundToTheRequestAndCurrencyDirection() {
        let Request = json!({"Provider":"example"});
        ValidateIdentity(GatewayOperation::PriceBooksRead, &Request, &Request).unwrap();
        assert!(
            ValidateIdentity(
                GatewayOperation::PriceBooksRead,
                &Request,
                &json!({"Provider":"other"})
            )
            .is_err()
        );
        for Operation in [
            GatewayOperation::PriceBooksQuote,
            GatewayOperation::BillingReview,
            GatewayOperation::BillingReestimate,
        ] {
            ValidateIdentity(Operation, &Request, &json!({"Request":Request})).unwrap();
            assert!(ValidateIdentity(Operation, &Request, &json!({"Request":{}})).is_err());
        }
        let Pair = json!({"From":"USD","To":"EUR"});
        let Rule = json!({"Kind":"ExchangeRates","From":"USD","To":"EUR"});
        for Operation in [
            GatewayOperation::BillingExchange,
            GatewayOperation::BillingSubscribe,
        ] {
            ValidateIdentity(Operation, &Pair, &Rule).unwrap();
            assert!(ValidateIdentity(Operation, &json!({"From":"EUR","To":"USD"}), &Rule).is_err());
        }
        ValidateIdentity(GatewayOperation::BillingPublish, &Rule, &Rule).unwrap();
        assert!(ValidateIdentity(GatewayOperation::BillingPublish, &Pair, &Rule).is_err());
    }

    #[test]
    fn ModelChangeReceiptMustConfirmTheReviewedTarget() {
        let Operation = GatewayOperation::ModelsChange;
        let mut Input = json!({"Target":"new","ProviderModel":"next"});
        let mut Output = json!({"Target":{"Id":"new","ProviderModel":"next"},"Applied":false,"Digest":"preview"});
        ValidateIdentity(Operation, &Input, &Output).unwrap();
        Input["Confirm"] = json!("preview");
        assert!(ValidateIdentity(Operation, &Input, &Output).is_err());
        Output["Applied"] = json!(true);
        ValidateIdentity(Operation, &Input, &Output).unwrap();
        Output["Digest"] = json!("changed");
        assert!(ValidateIdentity(Operation, &Input, &Output).is_err());
    }
    #[test]
    fn UsagePagesPreserveAttemptOwnershipAndFilterIdentity() {
        let Fixture: Value =
            serde_json::from_str(include_str!("../../../testdata/gateway-usage.json")).unwrap();
        ValidateDocument("GatewayUsagePage", &Fixture).unwrap();
        let Input = json!({"FromUnixMs":1794182400000_u64,"UntilUnixMs":1794268800000_u64,"Limit":1,"InstanceId":"accountA","Consumer":"Deferent.Generate","CallId":"call-evidence","State":"Uncertain"});
        ValidateIdentity(GatewayOperation::UsageQuery, &Input, &Fixture).unwrap();
        for Path in [
            "/Items/0/Attempt/CallId",
            "/Items/0/Attempt/Decision/CallId",
            "/Items/0/Attempt/Decision/AttemptId",
            "/Items/0/Attempt/Decision/Consumer",
            "/Items/0/Attempt/Decision/Target/Instance/Id",
        ] {
            let mut Wrong = Fixture.clone();
            *Wrong.pointer_mut(Path).unwrap() = json!("foreign");
            assert_eq!(
                ValidateIdentity(GatewayOperation::UsageQuery, &Input, &Wrong)
                    .unwrap_err()
                    .Code,
                "Protocol.Identity"
            );
        }
    }
    #[test]
    fn UsageAndListPagesWithoutTheirRequiredPositionsAreProtocolFaults() {
        let Fixture: Value =
            serde_json::from_str(include_str!("../../../testdata/gateway-usage.json")).unwrap();
        let Input =
            json!({"FromUnixMs":1794182400000_u64,"UntilUnixMs":1794268800000_u64,"Limit":1});
        ValidateIdentity(GatewayOperation::UsageQuery, &Input, &Fixture).unwrap();
        let Invalid = |Input: &Value, Value: &Value| {
            ValidateIdentity(GatewayOperation::UsageQuery, Input, Value)
                .unwrap_err()
                .Code
        };
        for Path in ["/Items/0/Sequence", "/Items/0/Attempt/CreatedAtUnixMs"] {
            let (Parent, Member) = Path.rsplit_once('/').unwrap();
            let mut Wrong = Fixture.clone();
            Wrong
                .pointer_mut(Parent)
                .unwrap()
                .as_object_mut()
                .unwrap()
                .remove(Member);
            assert_eq!(Invalid(&Input, &Wrong), "Protocol.Invalid", "{Path}");
        }
        for Member in ["Limit", "FromUnixMs", "UntilUnixMs"] {
            let mut Request = Input.clone();
            Request.as_object_mut().unwrap().remove(Member);
            assert_eq!(Invalid(&Request, &Fixture), "Protocol.Invalid", "{Member}");
        }
        let List = json!({"Kind":"Routes","Limit":2});
        let Page = json!({"Items":[{"Kind":"Routes","Value":{"Id":"a"}},{"Kind":"Routes","Value":{"Id":"b"}}]});
        ValidateIdentity(GatewayOperation::ConfigurationsList, &List, &Page).unwrap();
        let Unnamed = json!({"Items":[{"Kind":"Routes","Value":{}}]});
        assert_eq!(
            ValidateIdentity(GatewayOperation::ConfigurationsList, &List, &Unnamed)
                .unwrap_err()
                .Code,
            "Protocol.Invalid"
        );
        let Unordered = json!({"Items":[{"Kind":"Routes","Value":{"Id":"b"}},{"Kind":"Routes","Value":{"Id":"a"}}]});
        assert_eq!(
            ValidateIdentity(GatewayOperation::ConfigurationsList, &List, &Unordered)
                .unwrap_err()
                .Code,
            "Protocol.Identity"
        );
    }
    #[test]
    fn CredentialPayloadIsRedactedAndForeignReceiptsAreRejected() {
        let Command = GatewayCommand {
            Operation: GatewayOperation::CredentialsWrite,
            Input: json!({"SecretRef":"managed:a","OperationId":"op","Value":"never-in-debug","ExpectedRevision":2}),
        };
        assert!(!format!("{:?}", Command::Gateway(Command.clone())).contains("never-in-debug"));
        let Good = json!({"SecretRef":"managed:a","OperationId":"op","AppliedRevision":3,"Status":{"SecretRef":"managed:a"}});
        ValidateIdentity(Command.Operation, &Command.Input, &Good).unwrap();
        let mut Wrong = Good.clone();
        Wrong["OperationId"] = json!("other");
        assert!(ValidateIdentity(Command.Operation, &Command.Input, &Wrong).is_err());
        let mut Wrong = Good;
        Wrong["AppliedRevision"] = json!(4);
        assert!(ValidateIdentity(Command.Operation, &Command.Input, &Wrong).is_err());
    }
}
