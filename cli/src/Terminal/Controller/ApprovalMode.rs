//! The Session's approval mode: `/approve auto`, `/approve all`, `/approve ask`,
//! `/plan`, Shift+Tab and the launch flags `--auto` and `--approveAll`. Under
//! `approveAll` the Host approves each request of the Session as it is raised,
//! under `auto` those the Session's model judges safe; the Recipe's tools and the
//! Workspace's permissions stay the same.
use super::Actions::Handled;
use super::*;
use ArmillaryProtocol::{
    ApprovalMode, ApprovalModeUpdate, SessionMessageMode, SessionMessagesUpdate,
};

impl App {
    /// The approval mode of the Session shown.
    pub(crate) fn ApprovalMode(&self) -> ApprovalMode {
        self.Snapshot()
            .and_then(|Snapshot| {
                crate::Wire::Decode(&Snapshot["Session"]["ApprovalMode"]["Mode"]).ok()
            })
            .unwrap_or(ApprovalMode::Ask)
    }
    /// Asks the Host to put `session` in `mode`.
    pub(super) fn SetApprovalMode(&mut self, Session: String, Mode: ApprovalMode) {
        self.Spawn(
            Request::ApprovalMode(Session.clone(), Mode.clone()),
            Command::Session(SessionCommand::SetApprovalMode {
                Session,
                Update: ApprovalModeUpdate { Mode },
            }),
        );
    }
    /// Shift+Tab: asking, automatic, approving all, planning.
    pub(super) fn CycleApprovalMode(&mut self) {
        let Some(Session) = self.Session.clone() else {
            return;
        };
        let Mode = match self.ApprovalMode() {
            ApprovalMode::Ask => ApprovalMode::Auto,
            ApprovalMode::Auto => ApprovalMode::ApproveAll,
            ApprovalMode::ApproveAll => ApprovalMode::Plan,
            ApprovalMode::Plan => ApprovalMode::Ask,
        };
        self.SetApprovalMode(Session, Mode);
    }
    /// `/approve auto`, `/approve all` and `/approve ask`; `/approve` alone shows the usage.
    pub(super) fn ApproveCommand(&mut self, Words: &[&str]) -> Result<Handled> {
        let Mode = match Words {
            ["All"] => ApprovalMode::ApproveAll,
            ["Auto"] => ApprovalMode::Auto,
            ["Ask"] => ApprovalMode::Ask,
            ["Plan"] => ApprovalMode::Plan,
            _ => {
                self.Notice = self.Locale.T(M::ApprovalModeHelp);
                return Ok(Handled::Keep);
            }
        };
        let Session = self.SelectedSession()?;
        self.SetApprovalMode(Session, Mode);
        Ok(Handled::Clear)
    }
    /// `/messages wake`, `/messages hold` and `/messages off`: what the
    /// Session does with messages from other Sessions.
    pub(super) fn MessagesCommand(&mut self, Words: &[&str]) -> Result<Handled> {
        let Mode = match Words {
            ["Wake"] => SessionMessageMode::Wake,
            ["Hold"] => SessionMessageMode::Hold,
            ["Off"] => SessionMessageMode::Off,
            _ => {
                self.Notice = self.Locale.T(M::SessionMessagesHelp);
                return Ok(Handled::Keep);
            }
        };
        let Session = self.SelectedSession()?;
        self.Spawn(
            Request::Messages(Session.clone(), Mode.clone()),
            Command::Session(SessionCommand::SetMessages {
                Session,
                Update: SessionMessagesUpdate { Mode },
            }),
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
