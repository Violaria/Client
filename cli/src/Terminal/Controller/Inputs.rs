use super::*;
use crate::{
    App::Submission::{InputDirectory, InputSubmission},
    Ports::InputCommand,
};
use ArmillaryProtocol::{InputPriority, SessionInputRequest};

impl App {
    pub fn InputIds(&self) -> Vec<String> {
        let mut Ids = self.Draft.InputWithdrawals.clone();
        for Item in self
            .InputList
            .as_ref()
            .and_then(|List| List["Pending"].as_array())
            .into_iter()
            .flatten()
        {
            if Item.get("Source").is_none()
                && let Some(Id) = Item["Id"].as_str()
                && !Ids.iter().any(|Known| Known == Id)
            {
                Ids.push(Id.into());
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
        let List = match &self.InputList {
            Some(List) => crate::Inputs::Format(List, &self.Locale)?,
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
        self.InputList = None;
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
        let Pending = if let Some(Input) = Input {
            if crate::App::Submission::BashScript(&Input).is_some() {
                return Err(Failure::New(
                    "Session.Busy",
                    "Submit Bash mode when the Session is idle",
                ));
            }
            let (Input, Skill) = crate::Skills::Input(Input, self.Snapshot())?;
            let Attachments = self.TakeAttachments(&Session);
            Submission.Prepare(
                SessionInputRequest {
                    CompactionWindow: None,
                    WhenOnline: None,
                    Input,
                    Priority,
                    Skill,
                    Attachments,
                },
                None,
            )?
        } else {
            Submission
                .Pending()?
                .ok_or_else(|| Failure::New("Submission.Empty", "No queued submission"))?
        };
        let mut Words = Original.split_whitespace();
        let TypedCommand =
            Words.next() == Some("/input") && matches!(Words.next(), Some("Send" | "Retry"));
        let ClearIf = if TypedCommand {
            Original
        } else {
            crate::Skills::Draft(&Pending.Request.Input, Pending.Request.Skill.as_ref())
        };
        self.Pending = true;
        self.Submitting = true;
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            Reply {
                Request: Request::Input(InputRequest::Sent(Session, ClearIf)),
                Result: Submission.Submit(&Client, &Pending).await,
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
            Command::Input(InputCommand::Withdraw { Session, Id }),
        );
        Ok(())
    }
    pub(super) fn InputReply(&mut self, Request: InputRequest, Value: Value) -> Result<()> {
        match Request {
            InputRequest::Listed(Session) => {
                if self.Session.as_deref() == Some(&Session) {
                    crate::Inputs::ValidateResponse("SessionInputList", &Value, &Session, None)?;
                    self.InputList = Some(Value);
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
                crate::Inputs::ValidateResponse("SessionInput", &Value, &Session, Some(&Id))?;
                if Value["State"] != "Withdrawn" || Value.get("Source").is_some() {
                    return Err(Failure::New(
                        "Protocol.Invalid",
                        "Withdrawal was not confirmed",
                    ));
                }
                if self.Session.as_deref() == Some(&Session)
                    && !self.Draft.RestoredInputs.contains(&Id)
                {
                    let Request: SessionInputRequest =
                        serde_json::from_value(Value["Request"].clone())
                            .map_err(|Error| Failure::New("Protocol.Invalid", Error.to_string()))?;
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
