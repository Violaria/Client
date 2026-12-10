//! The Session's approval mode: `/approve all`, `/approve ask`, `/plan`, Shift+Tab and
//! the launch flag `--approveAll`. Under `approveAll` the Host approves each
//! request of the Session as it is raised; the Recipe's tools and the
//! Workspace's permissions stay the same.
use super::actions::Handled;
use super::*;
use armillaryProtocol::{ApprovalMode, ApprovalModeUpdate};

impl App {
    /// Whether the Session shown is in `approveAll`.
    pub(crate) fn approvingAll(&self) -> bool {
        self.snapshot()
            .is_some_and(|snapshot| snapshot["session"]["approvalMode"]["mode"] == "approveAll")
    }
    /// Whether the Session shown plans.
    pub(crate) fn planning(&self) -> bool {
        self.snapshot()
            .is_some_and(|snapshot| snapshot["session"]["approvalMode"]["mode"] == "plan")
    }
    /// Asks the Host to put `session` in `mode`.
    pub(super) fn setApprovalMode(&mut self, session: String, mode: ApprovalMode) {
        self.spawn(
            Request::ApprovalMode(session.clone(), mode.clone()),
            Command::Session(SessionCommand::SetApprovalMode {
                session,
                update: ApprovalModeUpdate { mode },
            }),
        );
    }
    /// Shift+Tab: asking, approving all, planning.
    pub(super) fn cycleApprovalMode(&mut self) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let mode = if self.approvingAll() {
            ApprovalMode::Plan
        } else if self.planning() {
            ApprovalMode::Ask
        } else {
            ApprovalMode::ApproveAll
        };
        self.setApprovalMode(session, mode);
    }
    /// `/approve all` and `/approve ask`; `/approve` alone shows the usage.
    pub(super) fn approveCommand(&mut self, words: &[&str]) -> Result<Handled> {
        let mode = match words {
            ["all"] => ApprovalMode::ApproveAll,
            ["ask"] => ApprovalMode::Ask,
            ["plan"] => ApprovalMode::Plan,
            _ => {
                self.notice = self.locale.t(M::ApprovalModeHelp);
                return Ok(Handled::Keep);
            }
        };
        let session = self.selectedSession()?;
        self.setApprovalMode(session, mode);
        Ok(Handled::Clear)
    }
    /// The status line after the Host set the mode.
    pub(super) fn approvalModeSet(&mut self, mode: &ApprovalMode) {
        let name = self.locale.t(match mode {
            ApprovalMode::ApproveAll => M::ApprovalModeApproveAll,
            ApprovalMode::Ask => M::ApprovalModeAsk,
            ApprovalMode::Plan => M::ApprovalModePlan,
        });
        self.notice = self.locale.t(M::ApprovalModeSet { mode: &name });
    }
}
