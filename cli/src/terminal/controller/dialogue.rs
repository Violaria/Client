//! The questions of `AskUserQuestion` and the plan of `ExitPlanMode`: the
//! dialog that answers such an approval request.
use super::*;
use std::collections::BTreeSet;

/// The answers so far to one approval request.
pub(crate) struct Dialogue {
    pub approval: Value,
    /// The question shown.
    pub index: usize,
    /// The options chosen of the question shown.
    pub chosen: BTreeSet<usize>,
    /// What the person types.
    pub text: String,
    answers: Vec<String>,
}
impl Dialogue {
    /// The dialog for an approval request, when it is answered in one.
    pub(super) fn of(approval: &Value) -> Option<Self> {
        matches!(
            approval["call"]["name"].as_str(),
            Some("AskUserQuestion" | "ExitPlanMode")
        )
        .then(|| Self {
            approval: approval.clone(),
            index: 0,
            chosen: BTreeSet::new(),
            text: String::new(),
            answers: Vec::new(),
        })
    }
    pub fn questions(&self) -> &[Value] {
        self.approval["call"]["arguments"]["questions"]
            .as_array()
            .map_or(&[], Vec::as_slice)
    }
    /// The question shown; a plan has none.
    pub fn question(&self) -> Option<&Value> {
        self.questions().get(self.index)
    }
    /// A key. Once everything is answered, the answers.
    fn key(&mut self, code: KeyCode) -> Option<Vec<String>> {
        match code {
            KeyCode::Backspace => {
                self.text.pop();
            }
            KeyCode::Enter => return self.confirm(),
            KeyCode::Char(letter) => {
                let option = letter
                    .to_digit(10)
                    .and_then(|number| usize::try_from(number).ok())
                    .filter(|_| self.text.is_empty());
                let options = self
                    .question()
                    .and_then(|question| question["options"].as_array())
                    .map_or(0, Vec::len);
                let several = self
                    .question()
                    .is_some_and(|question| question["multiSelect"] == true);
                match option {
                    Some(number) if (1..=options).contains(&number) => {
                        if !several {
                            self.chosen.clear();
                            self.chosen.insert(number - 1);
                            return self.confirm();
                        }
                        if !self.chosen.remove(&(number - 1)) {
                            self.chosen.insert(number - 1);
                        }
                    }
                    _ => self.text.push(letter),
                }
            }
            _ => {}
        }
        None
    }
    fn confirm(&mut self) -> Option<Vec<String>> {
        let text = self.text.trim().to_owned();
        let Some(question) = self.question() else {
            // A plan: what to change in it, or nothing.
            return Some(vec![text]);
        };
        let answer = if text.is_empty() {
            let labels: Vec<_> = question["options"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
                .filter(|(index, _)| self.chosen.contains(index))
                .filter_map(|(_, option)| option["label"].as_str())
                .collect();
            labels.join(", ")
        } else {
            text
        };
        if answer.is_empty() {
            return None;
        }
        self.answers.push(answer);
        self.index += 1;
        self.chosen.clear();
        self.text.clear();
        (self.index == self.questions().len()).then(|| std::mem::take(&mut self.answers))
    }
}

impl App {
    /// Opens the dialog of an approval request.
    pub(super) fn openApproval(&mut self, approval: Value) {
        self.dialogScroll = 0;
        self.dialog = match Dialogue::of(&approval) {
            Some(dialogue) => Dialog::Dialogue(Box::new(dialogue)),
            None => Dialog::Approval(approval),
        };
    }
    /// Shows a question once when it arrives and nothing else is open.
    pub(super) fn askPerson(&mut self) {
        if !matches!(self.dialog, Dialog::None) {
            return;
        }
        let Some(approval) = self.pendingApproval() else {
            return;
        };
        let id = approval["id"].as_str().map(str::to_owned);
        if id.is_some() && id != self.asked && Dialogue::of(&approval).is_some() {
            self.asked = id;
            self.openApproval(approval);
        }
    }
    pub(super) fn dialogueKey(&mut self, code: KeyCode) -> Result<()> {
        let Dialog::Dialogue(dialogue) = &mut self.dialog else {
            return Ok(());
        };
        let Some(answers) = dialogue.key(code) else {
            return Ok(());
        };
        let approval = crate::wire::text(&dialogue.approval, "id")?.to_owned();
        self.dialog = Dialog::None;
        self.spawn(
            Request::Operation,
            Command::Session(SessionCommand::Approve {
                approval,
                decision: "approve".into(),
                previewDigest: None,
                remember: None,
                answers: Some(answers.into_iter().collect()),
            }),
        );
        Ok(())
    }
    pub(super) fn dialoguePaste(&mut self, text: &str) {
        if let Dialog::Dialogue(dialogue) = &mut self.dialog
            && dialogue.text.len() + text.len() <= 8192
        {
            dialogue.text.extend(
                text.chars()
                    .map(|letter| if letter == '\n' { ' ' } else { letter }),
            );
        }
    }
}
