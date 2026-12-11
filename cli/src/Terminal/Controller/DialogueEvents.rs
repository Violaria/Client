//! The questions of `AskUserQuestion` and the plan of `ExitPlanMode`: the
//! dialog that answers such an approval request.
use super::*;
use std::collections::BTreeSet;

/// The answers so far to one approval request.
pub(crate) struct Dialogue {
    pub Approval: Value,
    /// The question shown.
    pub Index: usize,
    /// The options chosen of the question shown.
    pub Chosen: BTreeSet<usize>,
    /// What the person types.
    pub Text: String,
    Answers: Vec<String>,
}
impl Dialogue {
    /// The dialog for an approval request, when it is answered in one.
    pub(super) fn Of(Approval: &Value) -> Option<Self> {
        matches!(
            Approval["Call"]["Name"].as_str(),
            Some("AskUserQuestion" | "ExitPlanMode")
        )
        .then(|| Self {
            Approval: Approval.clone(),
            Index: 0,
            Chosen: BTreeSet::new(),
            Text: String::new(),
            Answers: Vec::new(),
        })
    }
    pub fn Questions(&self) -> &[Value] {
        self.Approval["Call"]["Arguments"]["Questions"]
            .as_array()
            .map_or(&[], Vec::as_slice)
    }
    /// The question shown; a plan has none.
    pub fn Question(&self) -> Option<&Value> {
        self.Questions().get(self.Index)
    }
    /// A key. Once everything is answered, the answers.
    fn Key(&mut self, Code: KeyCode) -> Option<Vec<String>> {
        match Code {
            KeyCode::Backspace => {
                self.Text.pop();
            }
            KeyCode::Enter => return self.Confirm(),
            KeyCode::Char(Letter) => {
                let Option = Letter
                    .to_digit(10)
                    .and_then(|Number| usize::try_from(Number).ok())
                    .filter(|_| self.Text.is_empty());
                let Options = self
                    .Question()
                    .and_then(|Question| Question["Options"].as_array())
                    .map_or(0, Vec::len);
                let Several = self
                    .Question()
                    .is_some_and(|Question| Question["MultiSelect"] == true);
                match Option {
                    Some(Number) if (1..=Options).contains(&Number) => {
                        if !Several {
                            self.Chosen.clear();
                            self.Chosen.insert(Number - 1);
                            return self.Confirm();
                        }
                        if !self.Chosen.remove(&(Number - 1)) {
                            self.Chosen.insert(Number - 1);
                        }
                    }
                    _ => self.Text.push(Letter),
                }
            }
            _ => {}
        }
        None
    }
    fn Confirm(&mut self) -> Option<Vec<String>> {
        let Text = self.Text.trim().to_owned();
        let Some(Question) = self.Question() else {
            // A plan: what to change in it, or nothing.
            return Some(vec![Text]);
        };
        let Answer = if Text.is_empty() {
            let Labels: Vec<_> = Question["Options"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
                .filter(|(Index, _)| self.Chosen.contains(Index))
                .filter_map(|(_, Option)| Option["Label"].as_str())
                .collect();
            Labels.join(", ")
        } else {
            Text
        };
        if Answer.is_empty() {
            return None;
        }
        self.Answers.push(Answer);
        self.Index += 1;
        self.Chosen.clear();
        self.Text.clear();
        (self.Index == self.Questions().len()).then(|| std::mem::take(&mut self.Answers))
    }
}

impl App {
    /// Opens the dialog of an approval request.
    pub(super) fn OpenApproval(&mut self, Approval: Value) {
        self.DialogScroll = 0;
        self.Dialog = match Dialogue::Of(&Approval) {
            Some(Dialogue) => Dialog::Dialogue(Box::new(Dialogue)),
            None => Dialog::Approval(Approval),
        };
    }
    /// Shows a question once when it arrives and nothing else is open.
    pub(super) fn AskPerson(&mut self) {
        if !matches!(self.Dialog, Dialog::None) {
            return;
        }
        let Some(Approval) = self.PendingApproval() else {
            return;
        };
        let Id = Approval["Id"].as_str().map(str::to_owned);
        if Id.is_some() && Id != self.Asked && Dialogue::Of(&Approval).is_some() {
            self.Asked = Id;
            self.OpenApproval(Approval);
        }
    }
    pub(super) fn DialogueKey(&mut self, Code: KeyCode) -> Result<()> {
        let Dialog::Dialogue(Dialogue) = &mut self.Dialog else {
            return Ok(());
        };
        let Some(Answers) = Dialogue.Key(Code) else {
            return Ok(());
        };
        let Shown = ArmillaryClient::PresentedApproval::Approval::FromView(&Dialogue.Approval)?;
        self.Dialog = Dialog::None;
        self.Spawn(
            Request::Operation,
            Shown.Decide("Approve", None, Some(Answers.into_iter().collect())),
        );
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
