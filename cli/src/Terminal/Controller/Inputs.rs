use super::*;
use crate::{
    App::Submission::{InputDirectory, InputSubmission},
    Ports::InputCommand,
};
use ArmillaryProtocol::InputPriority;

impl App {
    pub fn InputIds(&self) -> Vec<String> {
        let mut Ids = self.Draft.InputWithdrawals.clone();
        if let Ok(Conversation) = self.Conversation()
            && let Some(List) = &Conversation.Model().Inputs
        {
            for Item in &List.Pending {
                if Item.Source.is_none() && !Ids.contains(&Item.Id) {
                    Ids.push(Item.Id.clone());
                }
            }
        }
        Ids
    }
    pub fn InputDocument(&self) -> Result<String> {
        let Ids = self.InputIds();
        // An empty queue has nothing selected.
        let Selected = Ids
            .get(self.InputSelected)
            .map(String::as_str)
            .unwrap_or_default();
        let List = match &self.Conversation()?.Model().Inputs {
            Some(List) => crate::Inputs::Format(&json!(List), &self.Locale)?,
            None => self.Locale.T(M::Loading),
        };
        Ok(format!("{}: {Selected}\n{List}", self.Locale.T(M::InputId)))
    }

    pub(super) fn InputPending(&self, Session: &str) -> Result<bool> {
        Ok(
            InputSubmission::Open(&InputDirectory()?, &self.Scope, Session)?
                .Pending()?
                .is_some(),
        )
    }
    pub(super) fn OpenInputs(&mut self) {
        self.Dialog = Dialog::Inputs;
        self.DialogScroll = 0;
        self.InputSelected = 0;
        self.RefreshInputs();
    }
    pub(super) fn RefreshInputs(&mut self) {
        if !self.Jobs.is_empty() || !matches!(self.Dialog, Dialog::Inputs) {
            return;
        }
        if let Some(Session) = self.Session.clone() {
            self.Spawn(
                Request::Input(InputRequest::Listed(Session.clone())),
                Command::Input(InputCommand::List { Session }),
            );
        }
    }
    pub(super) fn QueueInput(
        &mut self,
        Priority: InputPriority,
        Input: Option<String>,
    ) -> Result<()> {
        let Session = self
            .Session
            .clone()
            .ok_or_else(|| Failure::New("Argument.Session", "Select a Session"))?;
        self.Persist()?;
        let Submission = InputSubmission::Open(&InputDirectory()?, &self.Scope, &Session)?;
        let Original = self.Editor.Buffer.Text.clone();
        let Request = if let Some(Input) = Input {
            let mut Request = self.Conversation()?.Queue(Input, Priority, None)?;
            Request.Attachments = self.TakeAttachments(&Session);
            Some(Request)
        } else {
            None
        };
        let Prepared =
            ArmillaryClientOrchestration::Outbox::Prepared::New(Submission, Request, None)?;
        let mut Words = Original.split_whitespace();
        let TypedCommand =
            Words.next() == Some("/input") && matches!(Words.next(), Some("Send" | "Retry"));
        let ClearIf = if TypedCommand {
            Original
        } else {
            crate::Skills::Draft(&Prepared.Request().Input, Prepared.Request().Skill.as_ref())
        };
        self.Pending = true;
        self.Submitting = true;
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            Reply {
                Request: Request::Input(InputRequest::Sent(Session, ClearIf)),
                Result: Prepared.Send(&Client).await,
            }
        });
        Ok(())
    }
    pub(super) fn WithdrawInput(&mut self, Id: String) -> Result<()> {
        let Session = self
            .Session
            .clone()
            .ok_or_else(|| Failure::New("Argument.Session", "Select a Session"))?;
        self.Persist()?;
        if !self.Draft.InputWithdrawals.contains(&Id) {
            let mut Draft = self.Draft.clone();
            Draft.InputWithdrawals.push(Id.clone());
            self.Store.Save(&Draft)?;
            self.Draft = Draft;
        }
        self.Spawn(
            Request::Input(InputRequest::Withdrawn(Session.clone(), Id.clone())),
            self.Conversation()?.Withdraw(Id),
        );
        Ok(())
    }
    pub(super) fn InputReply(&mut self, Request: InputRequest, Value: Value) -> Result<()> {
        match Request {
            InputRequest::Listed(Session) => {
                if self.Session.as_deref() == Some(&Session) {
                    self.ProjectionMut(&Session)
                        .ok_or_else(|| Failure::New("Argument.Session", "Select a session"))?
                        .State
                        .ReplaceInputs(&Value)?;
                }
            }
            InputRequest::Sent(Session, Original) => {
                crate::Inputs::ValidateResponse("SessionInput", &Value, &Session, None)?;
                if self.Session.as_deref() == Some(&Session) {
                    if self.Editor.Buffer.Text == Original {
                        self.Editor.Replace(String::new());
                        self.Persist()?;
                    }
                    self.Notice = self.Locale.T(M::InputAccepted {
                        Id: crate::Wire::Text(&Value, "Id")?,
                    });
                }
            }
            InputRequest::JobNotice(Session, Job) => {
                crate::Inputs::ValidateResponse("SessionInput", &Value, &Session, None)?;
                if Value["Source"]["Kind"] != "JobNotice" || Value["Source"]["TaskId"] != Job {
                    return Err(Failure::New(
                        "Protocol.Identity",
                        "Unexpected Job notification",
                    ));
                }
                if self.Session.as_deref() == Some(&Session) {
                    self.Notice = self.Locale.T(M::JobNoticeAccepted);
                }
            }
            InputRequest::Withdrawn(Session, Id) => {
                let Request =
                    ArmillaryClientOrchestration::Outbox::Withdrawn(&Value, &Session, &Id)?;
                if self.Session.as_deref() == Some(&Session)
                    && !self.Draft.RestoredInputs.contains(&Id)
                {
                    let Text = crate::Skills::Draft(&Request.Input, Request.Skill.as_ref());
                    let Combined = if self.Editor.Buffer.Text.is_empty() {
                        Text.to_owned()
                    } else {
                        format!("{Text}\n{}", self.Editor.Buffer.Text)
                    };
                    if Combined.len() > super::super::Editor::MaxInput {
                        return Err(Failure::New(
                            "Terminal.Limit",
                            "Draft too large; retrieve withdrawn input by ID",
                        ));
                    }
                    // One atomic local record: restoration and deduplication survive a crash together.
                    let mut Draft = self.Draft.clone();
                    Draft.Text = Combined.clone();
                    Draft.RestoredInputs.push(Id.clone());
                    Draft.InputWithdrawals.retain(|Pending| Pending != &Id);
                    self.Store.Save(&Draft)?;
                    self.Draft = Draft;
                    self.Editor.Replace(Combined);
                    self.Dialog = Dialog::None;
                } else if self.Session.as_deref() == Some(&Session) {
                    let mut Draft = self.Draft.clone();
                    Draft.InputWithdrawals.retain(|Pending| Pending != &Id);
                    self.Store.Save(&Draft)?;
                    self.Draft = Draft;
                }
            }
        }
        Ok(())
    }
}
