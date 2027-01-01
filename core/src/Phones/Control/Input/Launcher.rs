//! Only an explicitly authorized application may reopen its registered entry.
//! A visual step must use a bridge with the final page check for Launch.
use super::*;
use crate::Screens::{Capabilities, Discovery, Missing, Offer, TargetExtras};
use ArmillaryProtocol::ScreenComponent;

pub(super) struct Launcher;
impl Discovery<Binding> for Launcher {
    fn Id(&self) -> &'static str {
        "Launcher"
    }
    fn Discover<'a>(&'a self, B: &'a Binding) -> BoxFuture<'a, Vec<Offer>> {
        Box::pin(async move {
            if !Registry::HasDisplay(B, &[PhoneAction::Observe, PhoneAction::Launch]) {
                return vec![];
            }
            vec![Registry::Item(
                B,
                "Launcher",
                Capabilities {
                    Applications: true,
                    ..Default::default()
                },
            )]
        })
    }
}

impl TargetExtras<Binding, Value> for Launcher {
    type Answer = Option<Registry::Attachment>;
    type Error = Missing;
    fn Read<'a>(
        &'a self,
        _: Option<&'a ScreenComponent>,
        Query: Value,
    ) -> BoxFuture<'a, std::result::Result<Self::Answer, Self::Error>> {
        Box::pin(async move {
            Ok(
                (Query["Launcher"] == true).then_some(Registry::Attachment::Provider(
                    Method::Application,
                    &Launcher,
                )),
            )
        })
    }
}
impl Driver for Launcher {
    fn Prepare<'a>(&'a self, Endpoint: Endpoint<'a>, mut Input: Intent) -> Outcome<Issue<'a>> {
        let Some(ScreenAction::Open(App)) = &Input.Action else {
            return Err(Deny());
        };
        if Input.Command["Package"] != App.Application {
            return Err(Deny());
        }
        Endpoint
            .Guard
            .Policy
            .ok_or_else(Deny)?
            .Prepare(&App.Application, &mut Input.Command)
            .map_err(|_| Deny())?;
        Android::Bridge.Prepare(Endpoint, Input)
    }
}
