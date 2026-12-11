use super::*;
use crate::{
    App::Submission::{CronDirectory, CronSubmission},
    Ports::CronCommand,
};
impl App {
    pub(super) fn CronPending(&self, Session: &str) -> Result<bool> {
        Ok(
            CronSubmission::Open(&CronDirectory()?, &self.Scope, Session)?
                .Pending()?
                .is_some(),
        )
    }
    pub(super) fn OpenCrons(&mut self) {
        self.Dialog = Dialog::Crons;
        self.DialogScroll = 0;
        self.CronView = None;
        self.RefreshCrons();
    }
    pub(super) fn RefreshCrons(&mut self) {
        if !self.Jobs.is_empty() || !matches!(self.Dialog, Dialog::Crons) || self.CronHistory {
            return;
        }
        if let Some(Session) = self.Session.clone() {
            self.Spawn(
                Request::Crons(Session.clone()),
                Command::Cron(CronCommand::List { Session }),
            );
        }
    }
    pub(super) fn CreateCron(
        &mut self,
        Request: Option<ArmillaryProtocol::SessionCronRequest>,
    ) -> Result<()> {
        let Session = self
            .Session
            .clone()
            .ok_or_else(|| Failure::New("Argument.Session", "Select a Session"))?;
        self.Persist()?;
        let Submission = CronSubmission::Open(&CronDirectory()?, &self.Scope, &Session)?;
        let Pending = if let Some(Request) = Request {
            Submission.Prepare(Request, None)?
        } else {
            Submission
                .Pending()?
                .ok_or_else(|| Failure::New("Submission.Empty", "No pending Cron submission"))?
        };
        let Original = self.Editor.Buffer.Text.clone();
        self.Pending = true;
        self.Submitting = true;
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            Reply {
                Request: Request::CronCreated(Session, Original),
                Result: Submission.Submit(&Client, &Pending).await,
            }
        });
        Ok(())
    }
    pub(super) fn CronCommand(
        &mut self,
        Verb: &str,
        Id: &str,
        Argument: Option<&str>,
    ) -> Result<()> {
        let Session = self
            .Session
            .clone()
            .ok_or_else(|| Failure::New("Argument.Session", "Select a Session"))?;
        let Operation = match Verb {
            "Delete" => CronCommand::Delete {
                Session: Session.clone(),
                Id: Id.into(),
            },
            "Decide" => CronCommand::Decide {
                Session: Session.clone(),
                Id: Id.into(),
                Action: Argument
                    .ok_or_else(|| Failure::New("Argument.Missing", "Action"))?
                    .into(),
            },
            "Get" => CronCommand::Get {
                Session: Session.clone(),
                Id: Id.into(),
            },
            _ => CronCommand::Fires {
                Session: Session.clone(),
                Id: Id.into(),
                Before: Argument
                    .map(str::parse)
                    .transpose()
                    .map_err(|_| Failure::New("Argument.Cursor", "Invalid cursor"))?,
            },
        };
        self.Dialog = Dialog::Crons;
        self.DialogScroll = 0;
        self.CronHistory = true;
        self.Spawn(Request::Crons(Session), Command::Cron(Operation));
        Ok(())
    }
    pub(super) fn CronReply(&mut self, Request: Request, Value: Value) -> Result<()> {
        match Request {
            Request::Crons(Session) if self.Session.as_deref() == Some(&Session) => {
                self.CronView = Some(Value);
            }
            Request::CronCreated(Session, Original)
                if self.Session.as_deref() == Some(&Session) =>
            {
                if self.Editor.Buffer.Text == Original {
                    self.Editor.Replace(String::new());
                    self.Persist()?;
                }
                self.Notice = self.Locale.T(M::CronAccepted {
                    Id: crate::Wire::Text(&Value, "Id")?,
                });
                self.CronHistory = false;
                self.OpenCrons();
            }
            _ => (),
        }
        Ok(())
    }
}
