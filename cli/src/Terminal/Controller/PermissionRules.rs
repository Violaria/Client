//! Permission rules and Runs of unknown outcome: `/permissions` and
//! `/resolve`.
use super::Actions::Handled;
use super::*;

impl App {
    /// Shows the Host's permission rules.
    pub(super) fn openPermissionRules(&mut self) {
        self.dialog = Dialog::PermissionRules;
        self.dialogScroll = 0;
        self.permissionRulesView = None;
        self.notice = self.locale.t(M::PermissionRulePending);
        self.spawn(
            Request::PermissionRules,
            Command::Host(HostCommand::PermissionRules),
        );
    }
    /// `/permissions` and `/permissions remove RULE`.
    pub(super) fn permissionsCommand(&mut self, words: &[&str]) -> Handled {
        match words {
            [] => self.openPermissionRules(),
            ["remove", rule] => self.spawn(
                Request::PermissionRuleRemoved,
                Command::Host(HostCommand::RemovePermissionRule((*rule).into())),
            ),
            _ => {
                self.notice = self.locale.t(M::PermissionRuleTerminalHelp);
                return Handled::Keep;
            }
        }
        Handled::Clear
    }
    /// Shows the Run of unknown outcome; whether there is one.
    pub(super) fn openResolution(&mut self) -> bool {
        if self.unresolvedRun().is_none() {
            return false;
        }
        self.dialog = Dialog::Resolution;
        self.dialogScroll = 0;
        self.refreshSnapshot();
        true
    }
    /// `/resolve` and `/resolve unknown|applied|notApplied [NOTE]`.
    pub(super) fn resolveCommand(&mut self, text: &str, words: &[&str]) -> Handled {
        match words {
            [] if self.openResolution() => Handled::Clear,
            [outcome @ ("unknown" | "applied" | "notApplied"), ..]
                if self.unresolvedRun().is_some() =>
            {
                let note = remainder(text, &["/resolve", outcome]);
                self.resolve(outcome, (!note.is_empty()).then(|| note.to_owned()));
                Handled::Clear
            }
            _ => {
                self.notice = self.locale.t(match self.unresolvedRun() {
                    Some(_) => M::RunResolveHelp,
                    None => M::RunResolveNone,
                });
                Handled::Keep
            }
        }
    }
    /// Says what became of the calls of unknown outcome.
    pub(super) fn resolve(&mut self, outcome: &str, note: Option<String>) {
        let Some(run) = self
            .unresolvedRun()
            .and_then(|run| run["id"].as_str())
            .map(str::to_owned)
        else {
            return;
        };
        self.spawn(
            Request::Operation,
            Command::Session(SessionCommand::Resolve {
                run,
                resolution: ArmillaryProtocol::RunResolution {
                    outcome: outcome.into(),
                    note,
                },
            }),
        );
        self.dialog = Dialog::None;
    }
}
