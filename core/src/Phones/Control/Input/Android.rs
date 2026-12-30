//! Android keeps its final page, focus and protected-field checks in the
//! instrumentation process immediately before the action.
use super::*;

pub(super) struct Bridge;

impl Driver for Bridge {
    fn Supports(&self, Kind: Kind) -> bool {
        matches!(
            Kind,
            Kind::Activate
                | Kind::Scroll
                | Kind::PresetText
                | Kind::PageBack
                | Kind::Touch
                | Kind::Drag
                | Kind::EditText
                | Kind::SystemBack
        )
    }

    fn Prepare<'a>(&'a self, Endpoint: Endpoint<'a>, Input: Intent<'a>) -> Outcome<Issue<'a>> {
        let Op = Input.Operation;
        let mut Command = match (Input.Kind, Input.Target) {
            (
                Kind::Touch | Kind::Drag | Kind::EditText | Kind::SystemBack,
                Target::Viewport(Check, Display),
            ) => {
                json!({"Action":Op.Action,"Package":Op.Package,"Visual":Display.Areas,
                    "Check":Check,"LabelDigest":Check["LabelDigest"],"Gesture":Op.Gesture,
                    "Key":Op.Key,"Revision":Input.Revision})
            }
            (
                Kind::Activate | Kind::Scroll | Kind::PresetText | Kind::PageBack,
                Target::Control(Index),
            ) => {
                let mut Command = Pages::ControlCommand(Op, Input.Revision, Index);
                if let Some(Policy) = Endpoint.Guard.Policy {
                    Policy
                        .Prepare(&Op.Package, &mut Command)
                        .map_err(|_| Deny())?;
                }
                Command
            }
            _ => return Err(Deny()),
        };
        Endpoint.Guard.Prepare(&mut Command);
        Ok(Box::pin(async move {
            Delivery::FromBridge(
                InvokeBridge(Endpoint.Transport, Endpoint.Component, &Command)
                    .await
                    .and_then(|Reply| Endpoint.Guard.Inspect(Reply)),
            )
        }))
    }
}
