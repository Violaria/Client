//! The approval mode of the Sessions this process creates and opens, and
//! whether it creates them anonymous (`--anonymous`).
//! `--approveAll` (`-y`) puts the Session the terminal opens and every Session
//! created in this launch in `approveAll`; the client setting `approvalMode`
//! does so for the Sessions created.
use armillaryProtocol::ApprovalMode;
use std::sync::OnceLock;

static MODE: OnceLock<(bool, bool)> = OnceLock::new();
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
pub fn set(launch: bool, configured: bool) {
    let _ = MODE.set((launch, configured));
}
/// Whether this launch asked for `approveAll`.
pub fn launch() -> bool {
    MODE.get().is_some_and(|(launch, _)| *launch)
}
/// The mode a Session created by this process starts in.
pub fn forNew() -> Option<ApprovalMode> {
    MODE.get()
        .is_some_and(|(launch, configured)| *launch || *configured)
        .then_some(ApprovalMode::ApproveAll)
}
