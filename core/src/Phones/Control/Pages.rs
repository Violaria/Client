//! Translate verified adapter pages into expiring references. Generic adapters cannot opt into fixture actions.
use super::*;

pub(super) fn CommandFor(Op: &PhoneOperation, Page: Option<Page>) -> Outcome<Value> {
    if Op.Package != Lab && Business::Restricted(&Op.Action) {
        return Err(Deny());
    }
    if Op.Action == PhoneAction::Launch {
        return Ok(json!({"Action":"Launch"}));
    }
    let Page = Page.ok_or_else(Stale)?;
    if Business::Restricted(&Op.Action) {
        CheckControlPage(Op, &Page)?;
        if Page.Business.as_ref() != Some(&Op.Action) {
            return Err(Stale());
        }
        if matches!(Op.Action, PhoneAction::OpenChat | PhoneAction::SendMessage) && !Page.Viewed {
            return Err(Protected());
        }
        return Ok(json!({"Action":Op.Action,"Revision":Page.View.Revision}));
    }
    if Op.Action != PhoneAction::Screenshot {
        return Err(Deny());
    }
    let Target = Target(Op, &Page)?;
    Ok(ControlCommand(Op, &Page.View.Revision, Target))
}

fn CheckControlPage(Op: &PhoneOperation, Page: &Page) -> Outcome<()> {
    if Page.Package != Op.Package || !Page.View.Matches(Op.ObservationId.as_deref()) {
        return Err(Stale());
    }
    if Page.Visual.is_some() || Op.Gesture.is_some() {
        return Err(Deny());
    }
    Ok(())
}

pub(super) fn Target(Op: &PhoneOperation, Page: &Page) -> Outcome<Option<u64>> {
    CheckControlPage(Op, Page)?;
    if let Some(Kind) = &Page.Business
        && (*Kind != PhoneAction::SendMessage || Op.Action != PhoneAction::Input)
    {
        return Err(Protected());
    }
    let Target = Op
        .Reference
        .as_ref()
        .map(|Id| Page.View.Target(Id))
        .transpose()?;
    Ok(Target)
}

pub(super) fn ControlCommand(Op: &PhoneOperation, Revision: &str, Target: Option<u64>) -> Value {
    json!({"Action":Op.Action,"Revision":Revision,"Target":Target,"Direction":Op.Direction,"Key":Op.Key,"ContentId":Op.ContentId})
}

pub(super) async fn Observe(
    Transport: &str,
    Component: &str,
    Op: &PhoneOperation,
    Held: &mut Lease,
    Guard: &Interrupt::Guard<'_>,
) -> Outcome<PhoneObservation> {
    let Controls = Guard.Policy;
    let mut Command = json!({"Action":"Observe"});
    if let Some(Policy) = Controls {
        Policy
            .Prepare(&Op.Package, &mut Command)
            .map_err(|_| Deny())?;
    }
    Guard.Prepare(&mut Command);
    let Value = Guard.Read(Transport, Component, &Command).await?;
    let Revision = Value["Revision"]
        .as_str()
        .filter(|Text| Text.len() == 64 && Text.bytes().all(|B| B.is_ascii_hexdigit()))
        .ok_or_else(Protected)?;
    let Items = Value["Elements"]
        .as_array()
        .filter(|V| V.len() <= ArmillaryProtocol::LimitPhoneElements as usize)
        .ok_or_else(Deny)?;
    let mut Page = Page {
        Package: Op.Package.clone(),
        Visual: None,
        Business: None,
        Viewed: false,
        View: Observation::New(Revision.into()),
    };
    let mut Elements = Vec::new();
    for (Index, Item) in Items.iter().enumerate() {
        let Role = Item["Role"].as_str().ok_or_else(Deny)?;
        if Role == "Readout" {
            let (Role, Text) = Controls
                .ok_or_else(Deny)?
                .Readout(Item)
                .map_err(|_| Deny())?;
            Elements.push(PhoneElement {
                Reference: Uuid::new_v4().to_string(),
                Role,
                Label: Some(Text),
                Enabled: false,
            });
            continue;
        }
        if !matches!(Role, "Button" | "Field" | "List" | "Text") {
            if Op.Package != Lab {
                return Err(Deny());
            }
            let Kind: PhoneAction = serde_json::from_value(json!(Role)).map_err(|_| Deny())?;
            if Op.Package != Lab || Index != 0 || !Business::Restricted(&Kind) {
                return Err(Deny());
            }
            Page.Business = Some(Kind);
        }
        let Enabled = Item["Enabled"].as_bool().ok_or_else(Deny)?;
        let Reference = Page.View.Bind(Index as u64, Enabled);
        Elements.push(PhoneElement {
            Reference,
            Role: Role.into(),
            Label: Controls
                .map(|Policy| Policy.Label(Item))
                .transpose()
                .map_err(|_| Deny())?,
            Enabled,
        });
    }
    let View = PhoneObservation {
        ObservationId: Page.View.Id.clone(),
        Generation: Held.Permit.Generation,
        ConnectionId: Op.ConnectionId.clone(),
        PhoneId: Op.PhoneId.clone(),
        Package: Op.Package.clone(),
        Elements,
    };
    Held.Page = Some(Page);
    Ok(View)
}
