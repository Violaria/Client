use super::*;
use crate::{
    App::Submission::{CronSubmission, cronDirectory},
    Ports::CronCommand,
};
impl App {
    pub(super) fn cronPending(&self, session: &str) -> Result<bool> {
        Ok(
            CronSubmission::open(&cronDirectory()?, &self.scope, session)?
                .pending()?
                .is_some(),
        )
    }
    pub(super) fn openCrons(&mut self) {
        self.dialog = Dialog::Crons;
        self.dialogScroll = 0;
        self.cronView = None;
        self.refreshCrons();
    }
    pub(super) fn refreshCrons(&mut self) {
        if !self.jobs.is_empty() || !matches!(self.dialog, Dialog::Crons) || self.cronHistory {
            return;
        }
        if let Some(session) = self.session.clone() {
            self.spawn(
                Request::Crons(session.clone()),
                Command::Cron(CronCommand::List { session }),
            );
        }
    }
    pub(super) fn createCron(
        &mut self,
        request: Option<ArmillaryProtocol::SessionCronRequest>,
    ) -> Result<()> {
        let session = self
            .session
            .clone()
            .ok_or_else(|| Failure::new("argument.session", "Select a Session"))?;
        self.persist()?;
        let submission = CronSubmission::open(&cronDirectory()?, &self.scope, &session)?;
        let pending = if let Some(request) = request {
            submission.prepare(request, None)?
        } else {
            submission
                .pending()?
                .ok_or_else(|| Failure::new("submission.empty", "No pending Cron submission"))?
        };
        let original = self.editor.buffer.text.clone();
        self.pending = true;
        let client = self.client.clone();
        self.jobs.spawn(async move {
            Reply {
                request: Request::CronCreated(session, original),
                result: submission.submit(&client, &pending).await,
            }
        });
        Ok(())
    }
    pub(super) fn cronCommand(
        &mut self,
        verb: &str,
        id: &str,
        argument: Option<&str>,
    ) -> Result<()> {
        let session = self
            .session
            .clone()
            .ok_or_else(|| Failure::new("argument.session", "Select a Session"))?;
        let operation = match verb {
            "delete" => CronCommand::Delete {
                session: session.clone(),
                id: id.into(),
            },
            "decide" => CronCommand::Decide {
                session: session.clone(),
                id: id.into(),
                action: argument
                    .ok_or_else(|| Failure::new("argument.missing", "action"))?
                    .into(),
            },
            "get" => CronCommand::Get {
                session: session.clone(),
                id: id.into(),
            },
            _ => CronCommand::Fires {
                session: session.clone(),
                id: id.into(),
                before: argument
                    .map(str::parse)
                    .transpose()
                    .map_err(|_| Failure::new("argument.cursor", "Invalid cursor"))?,
            },
        };
        self.dialog = Dialog::Crons;
        self.dialogScroll = 0;
        self.cronHistory = true;
        self.spawn(Request::Crons(session), Command::Cron(operation));
        Ok(())
    }
    pub(super) fn cronReply(&mut self, request: Request, value: Value) -> Result<()> {
        match request {
            Request::Crons(session) if self.session.as_deref() == Some(&session) => {
                self.cronView = Some(value);
            }
            Request::CronCreated(session, original)
                if self.session.as_deref() == Some(&session) =>
            {
                if self.editor.buffer.text == original {
                    self.editor.replace(String::new());
                    self.persist()?;
                }
                self.notice = self.locale.t(M::CronAccepted {
                    id: crate::Wire::text(&value, "id")?,
                });
                self.cronHistory = false;
                self.openCrons();
            }
            _ => (),
        }
        Ok(())
    }
}
