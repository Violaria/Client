use super::*;
pub use ArmillaryClientOrchestration::Dialogue::Dialogue;
impl App {
    /// Opens the dialog of an approval request.
    pub(super) fn OpenApproval(&mut self, Approval: Value) {
        self.DialogScroll = 0;
        if matches!(
            Approval["Call"]["Name"].as_str(),
            Some("AskUserQuestion" | "ExitPlanMode")
        ) {
            match crate::Wire::Decode(&Approval).and_then(|View| Dialogue::Of(&View)) {
                Ok(Some(Dialogue)) => self.Dialog = Dialog::Dialogue(Box::new(Dialogue)),
                Err(Error) => self.Report(Error),
                Ok(None) => {}
            }
        } else {
            self.Dialog = Dialog::Approval(Approval);
        }
    }
    pub(super) fn AskPerson(&mut self) {
        if !matches!(self.Dialog, Dialog::None) {
            return;
        }
        let Some(Approval) = self.PendingApproval() else {
            return;
        };
        if self.Asked.as_deref() != Some(&Approval.Id)
            && matches!(
                Approval.Call.Name.as_str(),
                "AskUserQuestion" | "ExitPlanMode"
            )
        {
            self.Asked = Some(Approval.Id.clone());
            self.OpenApproval(json!(Approval));
        }
    }
    pub(super) fn DialogueKey(&mut self, Code: KeyCode) -> Result<()> {
        let Dialog::Dialogue(Dialogue) = &mut self.Dialog else {
            return Ok(());
        };
        let Answers = match Code {
            KeyCode::Enter => Dialogue.Confirm(),
            KeyCode::Char(Letter) => Dialogue.Type(Letter),
            KeyCode::Backspace => {
                Dialogue.Text.pop();
                None
            }
            _ => None,
        };
        let Some(Answers) = Answers else {
            return Ok(());
        };
        let Shown = Dialogue.Approval.clone();
        let Command = self
            .Conversation()?
            .Answer(&Shown, "Approve", None, Some(Answers))?;
        self.Dialog = Dialog::None;
        self.Spawn(Request::Operation, Command);
        Ok(())
    }
    pub(super) fn DialoguePaste(&mut self, Text: &str) {
        if let Dialog::Dialogue(Dialogue) = &mut self.Dialog
            && Dialogue.Text.len() + Text.len() <= 8192
        {
            Dialogue.Text.extend(
                Text.chars()
                    .map(|Letter| if Letter == '\n' { ' ' } else { Letter }),
            );
        }
    }
}
