//! The hooks a Host runs, as `armillary hook list` and `/hooks` show them.
use crate::{
    Locale,
    Messages::Message as M,
    Ports::{ClientPort, Command, HostCommand},
    Transport::{Failure, Result},
};
use ArmillaryProtocol::HookEvent;
use clap::ArgMatches;
use serde_json::Value;

pub async fn Execute(Client: &ClientPort, Args: &ArgMatches) -> Result<Value> {
    match Args.subcommand() {
        Some(("List", _)) => Client.Request(Command::Host(HostCommand::Hooks)).await,
        _ => Err(Failure::New("Argument.Command", "Unknown hook operation")),
    }
}
pub fn EventLabel(Event: &HookEvent) -> M<'static> {
    match Event {
        HookEvent::PreToolUse => M::HookPreToolUse,
        HookEvent::PostToolUse => M::HookPostToolUse,
        HookEvent::Stop => M::HookStop,
        HookEvent::SessionStart => M::HookSessionStart,
        HookEvent::SessionPause => M::HookSessionPause,
        HookEvent::SessionResume => M::HookSessionResume,
        HookEvent::SessionClose => M::HookSessionClose,
    }
}
/// The line that names the hook that asked for `approval`, if one did.
pub fn Notice(Approval: &Value, Locale: &Locale) -> Result<Option<String>> {
    let Some(Notice) = Approval.get("Hook") else {
        return Ok(None);
    };
    let Notice: ArmillaryProtocol::HookNotice = crate::Wire::Decode(Notice)?;
    Ok(Some(Locale.T(M::HookNotice {
        Hook: &Notice.Hook,
        Message: &Notice.Message,
    })))
}
