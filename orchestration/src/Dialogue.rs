//! The questions of `AskUserQuestion` and the plan of `ExitPlanMode`: the
//! dialog that answers such an approval request.
use ArmillaryClientCore::{
    Transport::{Failure, Result},
    Wire::Decode,
};
use ArmillaryProtocol::{ApprovalView, AskUserQuestionInput, DialogueQuestion, ExitPlanModeInput};
use std::collections::BTreeSet;

/// The answers so far to one approval request.
pub struct Dialogue {
    pub Approval: ApprovalView,
    Questions: Vec<DialogueQuestion>,
    pub Plan: Option<String>,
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
    pub fn Of(Approval: &ApprovalView) -> Result<Option<Self>> {
        let (Questions, Plan) = match Approval.Call.Name.as_str() {
            "AskUserQuestion" => {
                let Input: AskUserQuestionInput = Decode(&Approval.Call.Arguments)?;
                if Input.Questions.is_empty() {
                    return Err(Failure::New("Protocol.Invalid", "No questions"));
                }
                (Input.Questions, None)
            }
            "ExitPlanMode" => {
                let Input: ExitPlanModeInput = Decode(&Approval.Call.Arguments)?;
                (Vec::new(), Some(Input.Plan))
            }
            _ => return Ok(None),
        };
        Ok(Some(Self {
            Approval: Approval.clone(),
            Questions,
            Plan,
            Index: 0,
            Chosen: BTreeSet::new(),
            Text: String::new(),
            Answers: Vec::new(),
        }))
    }
    pub fn Questions(&self) -> &[DialogueQuestion] {
        &self.Questions
    }
    pub fn Question(&self) -> Option<&DialogueQuestion> {
        self.Questions.get(self.Index)
    }
    pub fn Type(&mut self, Letter: char) -> Option<Vec<String>> {
        let Option = Letter
            .to_digit(10)
            .and_then(|Number| usize::try_from(Number).ok())
            .filter(|_| self.Text.is_empty());
        let Options = self.Question().map_or(0, |Question| Question.Options.len());
        let Several = self
            .Question()
            .is_some_and(|Question| Question.MultiSelect == Some(true));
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
        None
    }
    pub fn Confirm(&mut self) -> Option<Vec<String>> {
        let Text = self.Text.trim().to_owned();
        let Some(Question) = self.Question() else {
            // A plan: what to change in it, or nothing.
            return Some(vec![Text]);
        };
        let Answer = if Text.is_empty() {
            let Labels: Vec<_> = Question
                .Options
                .iter()
                .enumerate()
                .filter(|(Index, _)| self.Chosen.contains(Index))
                .map(|(_, Option)| Option.Label.as_str())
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
