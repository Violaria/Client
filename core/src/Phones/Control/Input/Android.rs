//! Android keeps its final page, focus and protected-field checks in the
//! instrumentation process immediately before the action.
use super::*;

pub(super) struct Bridge;

impl Driver for Bridge {
    fn Prepare<'a>(&'a self, Endpoint: Endpoint<'a>, Input: Intent) -> Outcome<Issue<'a>> {
        let mut Command = Input.Command;
        if let Some(Action) = Input.Action {
            Encode(&Action, &mut Command)?;
        }
        Endpoint.Guard.Prepare(&mut Command);
        Ok(Box::pin(async move {
            Delivery::FromBridge(Endpoint.Invoke(&Command).await)
        }))
    }
}

// Only the bridge adapter encodes an atomic gesture. Pointer and wheel
// commands can never be reinterpreted as a phone swipe or single tap.
fn Encode(Action: &ScreenAction, Command: &mut Value) -> Outcome<()> {
    use ScreenAction::*;
    match Action {
        Click(A) if A.Button == ArmillaryProtocol::ScreenButton::Left => {}
        Drag(A) if A.Button == ArmillaryProtocol::ScreenButton::Left => {}
        LongPress(A) if Command["Gesture"]["HoldMs"] == A.DurationMs => {}
        Touch(A) if A.Contacts.len() == 1 => {}
        Key(A) if A.Name.as_deref() == Some("Back") && A.Code.is_none() => {
            Command["Key"] = json!("Back")
        }
        Type(_) | Open(_) => {}
        _ => return Err(Deny()),
    }
    Command["Action"] = json!(ArmillaryKernel::Screen::Permission(Action).ok_or_else(Deny)?);
    Ok(())
}

use super::Registry::{HasDisplay, Item};
use crate::Screens::{Capabilities, Discovery, InputBackend, Missing, Offer};
use ArmillaryProtocol::ScreenComponent;
pub(super) fn Declaration() -> Capabilities {
    Capabilities {
        Contacts: 1,
        TouchRange: 1000,
        ConsumerKeys: vec!["Back".into()],
        InputMethod: true,
        ..Capabilities::BridgeGesture()
    }
}
impl Discovery<Binding> for Bridge {
    fn Id(&self) -> &'static str {
        "Android"
    }
    fn Discover<'a>(&'a self, B: &'a Binding) -> BoxFuture<'a, Vec<Offer>> {
        Box::pin(async move {
            if !HasDisplay(B, &[]) {
                return vec![];
            }
            vec![
                Item(B, "Android", Declaration())
                    .WithMotion()
                    .WithLoop(Default::default()),
            ]
        })
    }
}
impl InputBackend<Binding> for Bridge {
    type Session = Box<dyn Driver>;
    #[cfg(test)]
    fn Fixture(&self) -> (Capabilities, Self::Session) {
        (Declaration(), Box::new(Bridge))
    }
    fn Open<'a>(
        &'a self,
        _: &'a Binding,
        _: &'a ScreenComponent,
        Ownership: crate::Screens::Ownership,
    ) -> BoxFuture<'a, std::result::Result<Self::Session, Missing>> {
        Box::pin(async move {
            if Ownership.Cancelled() {
                return Err(Missing::Input);
            }
            Ok(Box::new(Bridge) as Box<dyn Driver>)
        })
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn AtomicBridgeDoesNotCoerceUnsupportedCommands() {
        let Point = json!({"X":7,"Y":5});
        let Gear = crate::Screens::Equipment {
            Input: Declaration(),
            ..Default::default()
        };
        for A in [
            json!({"Kind":"Move","Point":Point}),
            json!({"Kind":"Scroll","Point":Point,"Steps":1}),
            json!({"Kind":"DoubleClick","Point":Point,"Button":"Left"}),
            json!({"Kind":"Click","Point":Point,"Button":"Right"}),
            json!({"Kind":"Key","Name":"Shift+A"}),
        ] {
            let Action = serde_json::from_value(A).unwrap();
            assert!(Gear.Plan(&Action).is_err());
            let mut Empty = json!({});
            assert_eq!(
                Encode(&Action, &mut Empty).unwrap_err().Code,
                "Phone.Denied"
            );
            assert_eq!(Empty, json!({}));
        }
        let Action =
            serde_json::from_value(json!({"Kind":"LongPress","DurationMs":721,"Point":Point}))
                .unwrap();
        let mut Command = json!({"Gesture":{"Point":Point,"HoldMs":73}});
        assert!(Encode(&Action, &mut Command).is_err());
        Command["Gesture"]["HoldMs"] = json!(721);
        Encode(&Action, &mut Command).unwrap();
        assert_eq!(
            Command,
            json!({"Action":"Tap","Gesture":{"Point":Point,"HoldMs":721}})
        );
    }
}
