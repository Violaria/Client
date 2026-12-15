//! The approval mode of the Sessions this process creates and opens, and
//! whether it creates them anonymous (`--anonymous`).
//! `--approveAll` (`-y`) and `--auto` put the Session the terminal opens and
//! every Session created in this launch in that mode; the client setting
//! `approvalMode` does so for the Sessions created.
use ArmillaryProtocol::ApprovalMode;
use std::sync::OnceLock;

static ModeCell: OnceLock<(Option<ApprovalMode>, Option<ApprovalMode>)> = OnceLock::new();
static AnonymousCell: OnceLock<bool> = OnceLock::new();

/// Records whether this launch creates anonymous Sessions.
pub fn SetAnonymous(Anonymous: bool) {
    AnonymousCell.get_or_init(|| Anonymous);
}
/// `Some(true)` when the Sessions this process creates are anonymous.
pub fn Anonymous() -> Option<bool> {
    AnonymousCell.get().copied().filter(|Anonymous| *Anonymous)
}

/// Records the launch flag and the saved default once per process.
pub fn Set(Launch: Option<ApprovalMode>, Configured: Option<ApprovalMode>) {
    ModeCell.get_or_init(|| (Launch, Configured));
}
/// The mode this launch asked for.
pub fn Launch() -> Option<ApprovalMode> {
    ModeCell.get().and_then(|(Launch, _)| Launch.clone())
}
/// The mode a Session created by this process starts in.
pub fn ForNew() -> Option<ApprovalMode> {
    let (Launch, Configured) = ModeCell.get()?;
    Launch
        .clone()
        .or_else(|| Configured.clone())
        .filter(|Mode| *Mode != ApprovalMode::Ask)
}
