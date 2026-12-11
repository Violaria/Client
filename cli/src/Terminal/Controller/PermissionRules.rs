//! Permission rules and Runs of unknown outcome: `/permissions` and
//! `/resolve`.
use super::Actions::Handled;
use super::*;

impl App {
    /// Shows the Host's permission rules.
    pub(super) fn OpenPermissionRules(&mut self) {
        self.Dialog = Dialog::PermissionRules;
        self.DialogScroll = 0;
        self.PermissionRulesView = None;
        self.Notice = self.Locale.T(M::PermissionRulePending);
        self.Spawn(
            Request::PermissionRules,
            Command::Host(HostCommand::PermissionRules),
        );
    }
    /// `/permissions` and `/permissions remove RULE`.
    pub(super) fn PermissionsCommand(&mut self, Words: &[&str]) -> Handled {
        match Words {
            [] => self.OpenPermissionRules(),
            ["Remove", Rule] => self.Spawn(
                Request::PermissionRuleRemoved,
                Command::Host(HostCommand::RemovePermissionRule((*Rule).into())),
            ),
            _ => {
                self.Notice = self.Locale.T(M::PermissionRuleTerminalHelp);
                return Handled::Keep;
            }
        }
        Handled::Clear
    }
    /// Shows the Run of unknown outcome; whether there is one.
    pub(super) fn OpenResolution(&mut self) -> bool {
        if self.UnresolvedRun().is_none() {
            return false;
        }
        self.Dialog = Dialog::Resolution;
        self.DialogScroll = 0;
        self.RefreshSnapshot();
        true
    }
    /// `/resolve` and `/resolve unknown|applied|notApplied [NOTE]`.
    pub(super) fn ResolveCommand(&mut self, Text: &str, Words: &[&str]) -> Handled {
        match Words {
            [] if self.OpenResolution() => Handled::Clear,
            [Outcome @ ("Unknown" | "Applied" | "NotApplied"), ..]
                if self.UnresolvedRun().is_some() =>
            {
                let Note = Remainder(Text, &["/resolve", Outcome]);
                self.Resolve(Outcome, (!Note.is_empty()).then(|| Note.to_owned()));
                Handled::Clear
            }
            _ => {
                self.Notice = self.Locale.T(match self.UnresolvedRun() {
                    Some(_) => M::RunResolveHelp,
                    None => M::RunResolveNone,
                });
                Handled::Keep
            }
        }
    }
    /// Says what became of the calls of unknown outcome.
    pub(super) fn Resolve(&mut self, Outcome: &str, Note: Option<String>) {
        let Some(Run) = self
            .UnresolvedRun()
            .and_then(|Run| Run["Id"].as_str())
            .map(str::to_owned)
        else {
            return;
        };
        self.Spawn(
            Request::Operation,
            Command::Session(SessionCommand::Resolve {
                Run,
                Resolution: ArmillaryProtocol::RunResolution {
                    Outcome: Outcome.into(),
                    Note,
                },
            }),
        );
        self.Dialog = Dialog::None;
    }
}
