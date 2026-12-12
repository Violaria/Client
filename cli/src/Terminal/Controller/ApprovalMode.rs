//! The Session's approval mode: `/approve auto`, `/approve all`, `/approve ask`,
//! `/plan`, Shift+Tab and the launch flags `--auto` and `--approveAll`. Under
//! `approveAll` the Host approves each request of the Session as it is raised,
//! under `auto` those the Session's model judges safe; the Recipe's tools and the
//! Workspace's permissions stay the same.
use super::Actions::Handled;
use super::*;
use ArmillaryProtocol::{ApprovalMode, SessionMessageMode};

use ArmillaryClientOrchestration::Settings as Shared;
impl App {
    /// The approval mode of the Session shown.
    pub(crate) fn ApprovalMode(&self) -> ApprovalMode {
        self.Conversation()
            .ok()
            .and_then(|State| {
                State
                    .Model()
                    .Session
                    .ApprovalMode
                    .as_ref()
                    .map(|View| View.Mode.clone())
            })
            .unwrap_or(ApprovalMode::Ask)
    }
    /// Asks the Host to put `session` in `mode`.
    pub(super) fn SetApprovalMode(&mut self, Session: String, Mode: ApprovalMode) {
        self.Spawn(
            Request::ApprovalMode(Session.clone(), Mode.clone()),
            Shared::SetMode(Session, Mode),
        );
    }
    /// Shift+Tab: asking, automatic, approving all, planning.
    pub(super) fn CycleApprovalMode(&mut self) {
        let Some(Session) = self.Session.clone() else {
            return;
        };
        let Mode = Shared::NextMode(self.ApprovalMode());
        self.SetApprovalMode(Session, Mode);
    }
    /// `/approve auto`, `/approve all` and `/approve ask`; `/approve` alone shows the usage.
    pub(super) fn ApproveCommand(&mut self, Mode: Option<ApprovalMode>) -> Result<Handled> {
        let Some(Mode) = Mode else {
            self.Notice = self.Locale.T(M::ApprovalModeHelp);
            return Ok(Handled::Keep);
        };
        let Session = self.SelectedSession()?;
        self.SetApprovalMode(Session, Mode);
        Ok(Handled::Clear)
    }
    /// `/messages wake`, `/messages hold` and `/messages off`: what the
    /// Session does with messages from other Sessions.
    pub(super) fn MessagesCommand(&mut self, Mode: Option<SessionMessageMode>) -> Result<Handled> {
        let Some(Mode) = Mode else {
            self.Notice = self.Locale.T(M::SessionMessagesHelp);
            return Ok(Handled::Keep);
        };
        let Session = self.SelectedSession()?;
        self.Spawn(
            Request::Messages(Session.clone(), Mode.clone()),
            Shared::SetMessages(Session, Mode),
        );
        Ok(Handled::Clear)
    }
    pub(super) fn MessagesSet(&mut self, Mode: &SessionMessageMode) {
        self.Notice = self.Locale.T(match Mode {
            SessionMessageMode::Wake => M::SessionMessagesWake,
            SessionMessageMode::Hold => M::SessionMessagesHold,
            SessionMessageMode::Off => M::SessionMessagesOff,
        });
    }
    /// The status line after the Host set the mode.
    pub(super) fn ApprovalModeSet(&mut self, Mode: &ApprovalMode) {
        let Name = self.Locale.T(match Mode {
            ApprovalMode::ApproveAll => M::ApprovalModeApproveAll,
            ApprovalMode::Ask => M::ApprovalModeAsk,
            ApprovalMode::Plan => M::ApprovalModePlan,
            ApprovalMode::Auto => M::ApprovalModeAuto,
        });
        self.Notice = self.Locale.T(M::ApprovalModeSet { Mode: &Name });
    }
}
