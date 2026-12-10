use super::*;
use crate::candidates::{CandidateMutation, CandidateSubmission, TerminalAction, directory};
use crate::ports::CandidateCommand;

impl App {
    pub(super) fn candidatePending(&self, session: &str) -> Result<bool> {
        Ok(
            CandidateSubmission::open(&directory()?, &self.scope, session)?
                .pending()?
                .is_some(),
        )
    }
    pub(super) fn refreshCandidates(&mut self) {
        if self.busy() || !matches!(self.dialog, Dialog::Candidates) {
            return;
        }
        if let (Some(session), Some(query)) = (self.session.clone(), self.candidateQuery.clone()) {
            match self.candidatePending(&session) {
                Ok(false) => {}
                // The view of a pending mutation stays until its submission settles.
                Ok(true) => return,
                Err(error) => {
                    self.report(error);
                    return;
                }
            }
            self.spawn(
                Request::Candidate(CandidateRequest::Listed(session, self.candidateEpoch)),
                Command::Candidate(query),
            );
        }
    }
    pub(super) fn mutateCandidate(&mut self, mutation: Option<CandidateMutation>) -> Result<()> {
        let session = self
            .session
            .clone()
            .ok_or_else(|| Failure::new("argument.session", "Select a Session"))?;
        self.persist()?;
        let submission = CandidateSubmission::open(&directory()?, &self.scope, &session)?;
        let original = mutation.as_ref().map(|_| self.editor.buffer.text.clone());
        let pending = if let Some(mutation) = mutation {
            submission.prepare(mutation, None)?
        } else {
            submission
                .pending()?
                .ok_or_else(|| Failure::new("submission.empty", "No pending candidate operation"))?
        };
        let attempt = match &pending.request {
            CandidateMutation::Choose { attempt, .. } => attempt.clone(),
            CandidateMutation::Recover { request, .. } => request.attemptId.clone(),
        };
        self.candidateEpoch = self.candidateEpoch.wrapping_add(1);
        let epoch = self.candidateEpoch;
        self.candidateQuery = Some(CandidateCommand::Get {
            session: session.clone(),
            attempt,
        });
        self.candidateView =
            Some(json!({"mutation":pending.request,"key":pending.key,"attempts":pending.attempts}));
        self.dialog = Dialog::Candidates;
        self.dialogScroll = 0;
        self.pending = true;
        let client = self.client.clone();
        self.jobs.spawn(async move {
            Reply {
                request: Request::Candidate(CandidateRequest::Changed(session, original, epoch)),
                result: submission.submit(&client, &pending).await,
            }
        });
        Ok(())
    }
    pub(super) fn candidateReply(
        &mut self,
        request: CandidateRequest,
        result: Result<Value>,
    ) -> Result<()> {
        let (session, epoch, changed, original) = match request {
            CandidateRequest::Listed(session, epoch) => (session, epoch, false, None),
            CandidateRequest::Changed(session, original, epoch) => (session, epoch, true, original),
        };
        if self.session.as_deref() != Some(&session) {
            return Ok(());
        }
        if changed {
            self.pending = self.candidatePending(&session)?
                || self.agentPending(&session)?
                || self.cronPending(&session)?
                || self.inputPending(&session)?
                || Submission::open(&stateDirectory()?, &self.scope, &session)?
                    .pending()?
                    .is_some();
            if result.is_ok() {
                if original.as_deref() == Some(self.editor.buffer.text.as_str()) {
                    self.editor.replace(String::new());
                    self.persist()?;
                }
                self.spawn(
                    Request::Snapshot(session.clone()),
                    Command::Session(SessionCommand::Snapshot(session)),
                );
            }
        }
        if epoch != self.candidateEpoch {
            return Ok(());
        }
        let value = result?;
        if matches!(self.dialog, Dialog::Candidates) {
            if !changed || value.get("attemptId").is_some() {
                self.candidateView = Some(value);
            }
            self.notice = self.locale.t(M::CandidateHelp);
        }
        Ok(())
    }
    pub(super) fn candidateTextCommand(&mut self, text: &str) -> Result<bool> {
        let Some(action) = crate::candidates::terminalAction(text, self.session.as_deref())? else {
            return Ok(false);
        };
        match action {
            TerminalAction::Mutate(mutation) => self.mutateCandidate(Some(mutation))?,
            TerminalAction::Retry => self.mutateCandidate(None)?,
            TerminalAction::Query(query) => {
                let session = self.resetCandidatePanel();
                self.candidateQuery = Some(query.clone());
                self.spawn(
                    Request::Candidate(CandidateRequest::Listed(session, self.candidateEpoch)),
                    Command::Candidate(query),
                );
                self.consumeCommand(text)?;
            }
            TerminalAction::Pending => {
                let session = self.resetCandidatePanel();
                let submission = CandidateSubmission::open(&directory()?, &self.scope, &session)?;
                let pending = submission.pending()?.ok_or_else(|| {
                    Failure::new("submission.empty", "No pending candidate operation")
                })?;
                self.candidateView = Some(
                    json!({"mutation":pending.request,"key":pending.key,"attempts":pending.attempts}),
                );
                self.consumeCommand(text)?;
            }
        }
        Ok(true)
    }
    // Opens an empty candidate panel under a new epoch and returns the Session that
    // `terminalAction` required before it produced the action.
    fn resetCandidatePanel(&mut self) -> String {
        self.candidateEpoch = self.candidateEpoch.wrapping_add(1);
        self.dialog = Dialog::Candidates;
        self.dialogScroll = 0;
        self.candidateView = None;
        self.candidateQuery = None;
        self.session.clone().expect("Validated Session")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn staleCandidatePagesDoNotReplaceANewQueryOrSessionOrEditor() {
        let root = tempfile::tempdir().unwrap();
        let token = root.path().join("token");
        std::fs::write(&token, "fixture").unwrap();
        std::fs::set_permissions(&token, std::os::unix::fs::PermissionsExt::from_mode(0o600))
            .unwrap();
        let client = ClientPort::remote("http://127.0.0.1:1", &token)
            .await
            .unwrap();
        let mut app = App::newIn(
            client,
            "en",
            "fixture",
            "fixture",
            Keys::load(None).unwrap(),
            root.path().join("drafts"),
            None,
        )
        .unwrap();
        app.session = Some("s".into());
        app.dialog = Dialog::Candidates;
        app.candidateEpoch = 2;
        app.editor.insert("unsent user draft");
        let before = app.editor.buffer.clone();
        app.reply(Reply {
            request: Request::Candidate(CandidateRequest::Listed("s".into(), 1)),
            result: Ok(json!({"items":["old page"]})),
        })
        .unwrap();
        app.reply(Reply {
            request: Request::Candidate(CandidateRequest::Listed("other".into(), 2)),
            result: Ok(json!({"items":["foreign page"]})),
        })
        .unwrap();
        assert!(app.candidateView.is_none());
        app.reply(Reply {
            request: Request::Candidate(CandidateRequest::Listed("s".into(), 2)),
            result: Ok(json!({"items":[]})),
        })
        .unwrap();
        assert_eq!(app.candidateView, Some(json!({"items":[]})));
        assert_eq!(app.editor.buffer, before);
        app.dialog = Dialog::None;
        app.reply(Reply {
            request: Request::Candidate(CandidateRequest::Listed("s".into(), 2)),
            result: Ok(json!({"items":["closed panel"]})),
        })
        .unwrap();
        assert_eq!(app.candidateView, Some(json!({"items":[]})));
    }
}
