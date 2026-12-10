//! The approval mode of the Sessions this process creates and opens, and
//! whether it creates them anonymous (`--anonymous`).
//! `--approveAll` (`-y`) and `--auto` put the Session the terminal opens and
//! every Session created in this launch in that mode; the client setting
//! `approvalMode` does so for the Sessions created.
use ArmillaryProtocol::ApprovalMode;
use std::sync::OnceLock;

static MODE: OnceLock<(Option<ApprovalMode>, Option<ApprovalMode>)> = OnceLock::new();
static ANONYMOUS: OnceLock<bool> = OnceLock::new();

/// Records whether this launch creates anonymous Sessions.
pub fn setAnonymous(anonymous: bool) {
    let _ = ANONYMOUS.set(anonymous);
}
/// `Some(true)` when the Sessions this process creates are anonymous.
pub fn anonymous() -> Option<bool> {
    ANONYMOUS.get().copied().filter(|anonymous| *anonymous)
}

/// Records the launch flag and the saved default once per process.
pub fn set(launch: Option<ApprovalMode>, configured: Option<ApprovalMode>) {
    let _ = MODE.set((launch, configured));
}
/// The mode this launch asked for.
pub fn launch() -> Option<ApprovalMode> {
    MODE.get().and_then(|(launch, _)| launch.clone())
}
/// The mode a Session created by this process starts in.
pub fn forNew() -> Option<ApprovalMode> {
    let (launch, configured) = MODE.get()?;
    launch
        .clone()
        .or_else(|| configured.clone())
        .filter(|mode| *mode != ApprovalMode::Ask)
}
