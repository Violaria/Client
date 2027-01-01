//! An optional, locally attested clipboard provider for an explicitly
//! authorized visual field. Never paste into a different or nonempty field.
use super::*;
use crate::Screens::{Capabilities, Discovery, Missing, Offer, TargetExtras};
use ArmillaryProtocol::ScreenComponent;

pub(super) struct Paste;
impl Discovery<Binding> for Paste {
    fn Id(&self) -> &'static str {
        "Clipboard"
    }
    fn Discover<'a>(&'a self, B: &'a Binding) -> BoxFuture<'a, Vec<Offer>> {
        Box::pin(async move {
            if !Registry::HasDisplay(B, &[PhoneAction::Observe, PhoneAction::Input]) {
                return vec![];
            }
            vec![Registry::Item(
                B,
                "Clipboard",
                Capabilities {
                    Clipboard: true,
                    ..Default::default()
                },
            )]
        })
    }
}
impl TargetExtras<Binding, Value> for Paste {
    type Answer = Option<Registry::Attachment>;
    type Error = Missing;
    fn Read<'a>(
        &'a self,
        _: Option<&'a ScreenComponent>,
        Query: Value,
    ) -> BoxFuture<'a, std::result::Result<Self::Answer, Self::Error>> {
        Box::pin(async move {
            Ok((Query["Paste"] == true)
                .then_some(Registry::Attachment::Provider(Method::Clipboard, &Paste)))
        })
    }
}
impl Driver for Paste {
    fn Prepare<'a>(&'a self, Endpoint: Endpoint<'a>, mut Input: Intent) -> Outcome<Issue<'a>> {
        if !matches!(Input.Action, Some(ScreenAction::Type(_))) {
            return Err(Deny());
        }
        Input.Command["Paste"] = json!(true);
        Android::Bridge.Prepare(Endpoint, Input)
    }
}
