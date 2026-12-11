use super::*;
use crate::Candidates::{CandidateMutation, CandidateSubmission, Directory, TerminalAction};
use crate::Ports::CandidateCommand;

impl App {
    pub(super) fn CandidatePending(&self, Session: &str) -> Result<bool> {
        Ok(
            CandidateSubmission::Open(&Directory()?, &self.Scope, Session)?
                .Pending()?
                .is_some(),
        )
    }
    pub(super) fn RefreshCandidates(&mut self) {
        if self.Busy() || !matches!(self.Dialog, Dialog::Candidates) {
            return;
        }
        if let (Some(Session), Some(Query)) = (self.Session.clone(), self.CandidateQuery.clone()) {
            match self.CandidatePending(&Session) {
                Ok(false) => {}
                // The view of a pending mutation stays until its submission settles.
                Ok(true) => return,
                Err(Error) => {
                    self.Report(Error);
                    return;
                }
            }
            self.Spawn(
                Request::Candidate(CandidateRequest::Listed(Session, self.CandidateEpoch)),
                Command::Candidate(Query),
            );
        }
    }
    pub(super) fn MutateCandidate(&mut self, Mutation: Option<CandidateMutation>) -> Result<()> {
        let Session = self
            .Session
            .clone()
            .ok_or_else(|| Failure::New("Argument.Session", "Select a Session"))?;
        self.Persist()?;
        let Submission = CandidateSubmission::Open(&Directory()?, &self.Scope, &Session)?;
        let Original = Mutation.as_ref().map(|_| self.Editor.Buffer.Text.clone());
        let Pending = if let Some(Mutation) = Mutation {
            Submission.Prepare(Mutation, None)?
        } else {
            Submission
                .Pending()?
                .ok_or_else(|| Failure::New("Submission.Empty", "No pending candidate operation"))?
        };
        let Attempt = match &Pending.Request {
            CandidateMutation::Choose { Attempt, .. } => Attempt.clone(),
            CandidateMutation::Recover { Request, .. } => Request.AttemptId.clone(),
        };
        self.CandidateEpoch = self.CandidateEpoch.wrapping_add(1);
        let Epoch = self.CandidateEpoch;
        self.CandidateQuery = Some(CandidateCommand::Get {
            Session: Session.clone(),
            Attempt,
        });
        self.CandidateView =
            Some(json!({"Mutation":Pending.Request,"Key":Pending.Key,"Attempts":Pending.Attempts}));
        self.Dialog = Dialog::Candidates;
        self.DialogScroll = 0;
        self.Pending = true;
        self.Submitting = true;
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            Reply {
                Request: Request::Candidate(CandidateRequest::Changed(Session, Original, Epoch)),
                Result: Submission.Submit(&Client, &Pending).await,
            }
        });
        Ok(())
    }
    pub(super) fn CandidateReply(
        &mut self,
        Request: CandidateRequest,
        Result: Result<Value>,
    ) -> Result<()> {
        let (Session, Epoch, Changed, Original) = match Request {
            CandidateRequest::Listed(Session, Epoch) => (Session, Epoch, false, None),
            CandidateRequest::Changed(Session, Original, Epoch) => (Session, Epoch, true, Original),
        };
        if self.Session.as_deref() != Some(&Session) {
            return Ok(());
        }
        if Changed {
            self.Pending = self.CandidatePending(&Session)?
                || self.AgentPending(&Session)?
                || self.CronPending(&Session)?
                || self.InputPending(&Session)?
                || Submission::Open(&StateDirectory()?, &self.Scope, &Session)?
                    .Pending()?
                    .is_some();
            if Result.is_ok() {
                if Original.as_deref() == Some(self.Editor.Buffer.Text.as_str()) {
                    self.Editor.Replace(String::new());
                    self.Persist()?;
                }
                self.Spawn(
                    Request::Snapshot(Session.clone()),
                    Command::Session(SessionCommand::Snapshot(Session)),
                );
            }
        }
        if Epoch != self.CandidateEpoch {
            return Ok(());
        }
        let Value = Result?;
        if matches!(self.Dialog, Dialog::Candidates) {
            if !Changed || Value.get("AttemptId").is_some() {
                self.CandidateView = Some(Value);
            }
            self.Notice = self.Locale.T(M::CandidateHelp);
        }
        Ok(())
    }
    pub(super) fn CandidateTextCommand(&mut self, Text: &str) -> Result<bool> {
        let Some(Action) = crate::Candidates::ParseTerminalAction(Text, self.Session.as_deref())?
        else {
            return Ok(false);
        };
        match Action {
            TerminalAction::Mutate(Mutation) => self.MutateCandidate(Some(Mutation))?,
            TerminalAction::Retry => self.MutateCandidate(None)?,
            TerminalAction::Query(Query) => {
                let Session = self.ResetCandidatePanel();
                self.CandidateQuery = Some(Query.clone());
                self.Spawn(
                    Request::Candidate(CandidateRequest::Listed(Session, self.CandidateEpoch)),
                    Command::Candidate(Query),
                );
                self.ConsumeCommand(Text)?;
            }
            TerminalAction::Pending => {
                let Session = self.ResetCandidatePanel();
                let Submission = CandidateSubmission::Open(&Directory()?, &self.Scope, &Session)?;
                let Pending = Submission.Pending()?.ok_or_else(|| {
                    Failure::New("Submission.Empty", "No pending candidate operation")
                })?;
                self.CandidateView = Some(
                    json!({"Mutation":Pending.Request,"Key":Pending.Key,"Attempts":Pending.Attempts}),
                );
                self.ConsumeCommand(Text)?;
            }
        }
        Ok(true)
    }
    // Opens an empty candidate panel under a new epoch and returns the Session that
    // `TerminalAction` required before it produced the action.
    fn ResetCandidatePanel(&mut self) -> String {
        self.CandidateEpoch = self.CandidateEpoch.wrapping_add(1);
        self.Dialog = Dialog::Candidates;
        self.DialogScroll = 0;
        self.CandidateView = None;
        self.CandidateQuery = None;
        self.Session.clone().expect("Validated Session")
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[tokio::test]
    async fn StaleCandidatePagesDoNotReplaceANewQueryOrSessionOrEditor() {
        let Root = tempfile::tempdir().unwrap();
        let Token = Root.path().join("token");
        crate::Durable::ReplaceFile(&Token, b"Fixture").unwrap();
        let Client = ClientPort::ConnectRemote("http://127.0.0.1:1", &Token)
            .await
            .unwrap();
        let mut App = App::NewIn(
            Client,
            "en",
            "Fixture",
            "Fixture",
            Keys::Load(None).unwrap(),
            Root.path().join("drafts"),
            None,
        )
        .unwrap();
        App.Session = Some("s".into());
        App.Dialog = Dialog::Candidates;
        App.CandidateEpoch = 2;
        App.Editor.Insert("unsent user draft");
        let Before = App.Editor.Buffer.clone();
        App.Reply(Reply {
            Request: Request::Candidate(CandidateRequest::Listed("s".into(), 1)),
            Result: Ok(json!({"Items":["old page"]})),
        })
        .unwrap();
        App.Reply(Reply {
            Request: Request::Candidate(CandidateRequest::Listed("Other".into(), 2)),
            Result: Ok(json!({"Items":["foreign page"]})),
        })
        .unwrap();
        assert!(App.CandidateView.is_none());
        App.Reply(Reply {
            Request: Request::Candidate(CandidateRequest::Listed("s".into(), 2)),
            Result: Ok(json!({"Items":[]})),
        })
        .unwrap();
        assert_eq!(App.CandidateView, Some(json!({"Items":[]})));
        assert_eq!(App.Editor.Buffer, Before);
        App.Dialog = Dialog::None;
        App.Reply(Reply {
            Request: Request::Candidate(CandidateRequest::Listed("s".into(), 2)),
            Result: Ok(json!({"Items":["closed panel"]})),
        })
        .unwrap();
        assert_eq!(App.CandidateView, Some(json!({"Items":[]})));
    }
}
