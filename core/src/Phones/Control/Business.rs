//! The model gets only a role and an opaque observation reference. Private
//! fields are read on demand by the operator, never cached in a lease.
use super::*;
use ArmillaryProtocol::PhoneReview;

pub(super) fn Restricted(Action: &PhoneAction) -> bool {
    matches!(
        Action,
        PhoneAction::OpenChat
            | PhoneAction::SendMessage
            | PhoneAction::Checkout
            | PhoneAction::Bill
    )
}

pub(super) async fn Read(
    Transport: &str,
    Kind: &PhoneAction,
    Id: &str,
) -> Outcome<(PhoneReview, String)> {
    let Response = Bridge(Transport, &json!({"Action":"Inspect"}))
        .await
        .map_err(|_| Protected())?;
    let Revision = Response["Revision"]
        .as_str()
        .filter(|V| V.len() == 64 && V.bytes().all(|B| B.is_ascii_hexdigit()))
        .ok_or_else(Protected)?;
    let mut Data = Response["Preview"].clone();
    if Data["Kind"] != json!(Kind) {
        return Err(Stale());
    }
    Data["ReviewId"] = json!(Id);
    ValidateDocument("PhoneReview", &Data).map_err(|_| Protected())?;
    let View = serde_json::from_value(Data).map_err(|_| Protected())?;
    Ok((View, Revision.to_string()))
}

// Already under both locks. Persist the fence first, even if the checkout
// has moved to a protected window. No commit command is sent to the phone.
pub(super) async fn Pause(
    Base: &Path,
    Op: &PhoneOperation,
    Registration: &str,
    Transport: &str,
    Command: &Value,
) -> Outcome<Value> {
    let Kind = match Op.Action {
        PhoneAction::Checkout => "Checkout",
        PhoneAction::Bill => "Bill",
        _ => return Err(Deny()),
    };
    let Id = Op.ObservationId.as_deref().ok_or_else(Stale)?;
    let Hold = format!("{Registration}:{Kind}:{Id}");
    crate::Durable::ReplaceFile(&Base.with_extension("hold"), Hold.as_bytes())
        .map_err(|_| Unknown())?;
    Ok(match Read(Transport, &Op.Action, Id).await {
        Ok((_, Revision)) if Command["Revision"] == Revision => json!("Done"),
        Ok(_) => json!("Stale"),
        Err(_) => json!("Protected"),
    })
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn RequireMatchingObservationAndViewedMessage() {
        let mut Op = PhoneOperation {
            PhoneId: "id".into(),
            ConnectionId: "conn".into(),
            Generation: 1,
            Package: Lab.into(),
            Action: PhoneAction::SendMessage,
            ObservationId: Some("one".into()),
            Reference: None,
            ContentId: None,
            Direction: None,
            Gesture: None,
            Locate: None,
            Screen: None,
            Key: None,
        };
        let Page = |Viewed| {
            Some(Page {
                Package: Lab.into(),
                View: Observation {
                    Id: "one".into(),
                    Revision: "private".into(),
                    Until: Instant::now() + Duration::from_secs(1),
                    Targets: HashMap::new(),
                },
                Visual: None,
                Business: Some(PhoneAction::SendMessage),
                Viewed,
            })
        };
        assert!(CommandFor(&Op, Page(false)).is_err());
        assert!(CommandFor(&Op, Page(true)).is_ok());
        assert!(CommandFor(&Op, None).is_err());
        Op.ObservationId = Some("other".into());
        assert!(CommandFor(&Op, Page(true)).is_err());
        Op.ObservationId = Some("one".into());
        for Other in [
            PhoneAction::OpenChat,
            PhoneAction::Tap,
            PhoneAction::Checkout,
            PhoneAction::Key,
            PhoneAction::Bill,
        ] {
            Op.Action = Other;
            assert!(CommandFor(&Op, Page(true)).is_err());
        }
    }
}
