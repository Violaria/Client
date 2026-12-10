//! The Session's approval mode: `/approve auto`, `/approve all`, `/approve ask`,
//! `/plan`, Shift+Tab and the launch flags `--auto` and `--approveAll`. Under
//! `approveAll` the Host approves each request of the Session as it is raised,
//! under `auto` those the Session's model judges safe; the Recipe's tools and the
//! Workspace's permissions stay the same.
use super::Actions::Handled;
use super::*;
use ArmillaryProtocol::{ApprovalMode, ApprovalModeUpdate};

impl App {
    /// The approval mode of the Session shown.
    pub(crate) fn approvalMode(&self) -> ApprovalMode {
        self.snapshot()
            .and_then(|snapshot| {
                crate::Wire::decode(&snapshot["session"]["approvalMode"]["mode"]).ok()
            })
            .unwrap_or(ApprovalMode::Ask)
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
    /// Shift+Tab: asking, automatic, approving all, planning.
    pub(super) fn cycleApprovalMode(&mut self) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let mode = match self.approvalMode() {
            ApprovalMode::Ask => ApprovalMode::Auto,
            ApprovalMode::Auto => ApprovalMode::ApproveAll,
            ApprovalMode::ApproveAll => ApprovalMode::Plan,
            ApprovalMode::Plan => ApprovalMode::Ask,
        };
        self.setApprovalMode(session, mode);
    }
    /// `/approve auto`, `/approve all` and `/approve ask`; `/approve` alone shows the usage.
    pub(super) fn approveCommand(&mut self, words: &[&str]) -> Result<Handled> {
        let mode = match words {
            ["all"] => ApprovalMode::ApproveAll,
            ["auto"] => ApprovalMode::Auto,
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
            ApprovalMode::Auto => M::ApprovalModeAuto,
        });
        self.notice = self.locale.t(M::ApprovalModeSet { mode: &name });
    }
}
