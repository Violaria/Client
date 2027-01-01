//! No lease or takeover state here. The caller owns the observation and
//! consumes it before admission. The run counter survives a new connection.
use super::*;
use ArmillaryKernel::Screen::{Control, Disposition, Refusal};
use ArmillaryProtocol::ScreenAction;
use std::time::Instant;

#[derive(Debug, PartialEq, Eq)]
pub enum Blocked {
    Frame(Refusal),
    Capability(Missing),
}

pub struct Session;
impl Session {
    pub fn Admit(
        Control: &mut Control,
        Equipment: &Equipment,
        Action: &ScreenAction,
        Timing: MotionPolicy,
    ) -> Result<(Disposition, Method, Playback::Sequence), Blocked> {
        let Method = Equipment.Plan(Action).map_err(Blocked::Capability)?;
        let Disposition = match Action {
            ScreenAction::Done(_) => Disposition::Done,
            ScreenAction::Say(_) => Disposition::Say,
            _ if Control.Policy().Preview() => Disposition::Preview,
            ScreenAction::Wait(_) => Disposition::Wait,
            _ => Disposition::Input,
        };
        let Batch = if Disposition == Disposition::Preview {
            Playback::Sequence {
                Events: vec![],
                Path: vec![],
            }
        } else {
            Playback::Sequence::Prepare(Action, Method, Timing).map_err(Blocked::Capability)?
        };
        Control
            .Charge(
                Instant::now(),
                Batch.Duration(),
                Disposition == Disposition::Done,
            )
            .map_err(Blocked::Frame)?;
        Ok((Disposition, Method, Batch))
    }
}
