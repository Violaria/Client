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

pub async fn execute(client: &ClientPort, args: &ArgMatches) -> Result<Value> {
    match args.subcommand() {
        Some(("list", _)) => client.request(Command::Host(HostCommand::Hooks)).await,
        _ => Err(Failure::new("argument.command", "Unknown hook operation")),
    }
}
pub fn eventLabel(event: &HookEvent) -> M<'static> {
    match event {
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
pub fn notice(approval: &Value, locale: &Locale) -> Result<Option<String>> {
    let Some(notice) = approval.get("hook") else {
        return Ok(None);
    };
    let notice: ArmillaryProtocol::HookNotice = crate::Wire::decode(notice)?;
    Ok(Some(locale.t(M::HookNotice {
        hook: &notice.hook,
        message: &notice.message,
    })))
}
