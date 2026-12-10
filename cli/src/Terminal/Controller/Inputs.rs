use super::*;
use crate::{
    App::Submission::{InputSubmission, inputDirectory},
    Ports::InputCommand,
};
use ArmillaryProtocol::{InputPriority, SessionInputRequest};

impl App {
    pub fn inputIds(&self) -> Vec<String> {
        let mut ids = self.draft.InputWithdrawals.clone();
        for item in self
            .inputList
            .as_ref()
            .and_then(|list| list["pending"].as_array())
            .into_iter()
            .flatten()
        {
            if item.get("source").is_none()
                && let Some(id) = item["id"].as_str()
                && !ids.iter().any(|known| known == id)
            {
                ids.push(id.into());
            }
        }
        ids
    }
    pub fn inputDocument(&self) -> Result<String> {
        let ids = self.inputIds();
        // An empty queue has nothing selected.
        let selected = ids
            .get(self.inputSelected)
            .map(String::as_str)
            .unwrap_or_default();
        let list = match &self.inputList {
            Some(list) => crate::Inputs::format(list, &self.locale)?,
            None => self.locale.t(M::Loading),
        };
        Ok(format!("{}: {selected}\n{list}", self.locale.t(M::InputId)))
    }

    pub(super) fn inputPending(&self, session: &str) -> Result<bool> {
        Ok(
            InputSubmission::open(&inputDirectory()?, &self.scope, session)?
                .pending()?
                .is_some(),
        )
    }
    pub(super) fn openInputs(&mut self) {
        self.dialog = Dialog::Inputs;
        self.dialogScroll = 0;
        self.inputSelected = 0;
        self.inputList = None;
        self.refreshInputs();
    }
    pub(super) fn refreshInputs(&mut self) {
        if !self.jobs.is_empty() || !matches!(self.dialog, Dialog::Inputs) {
            return;
        }
        if let Some(session) = self.session.clone() {
            self.spawn(
                Request::Input(InputRequest::Listed(session.clone())),
                Command::Input(InputCommand::List { session }),
            );
        }
    }
    pub(super) fn queueInput(
        &mut self,
        priority: InputPriority,
        input: Option<String>,
    ) -> Result<()> {
        let session = self
            .session
            .clone()
            .ok_or_else(|| Failure::new("argument.session", "Select a Session"))?;
        self.persist()?;
        let submission = InputSubmission::open(&inputDirectory()?, &self.scope, &session)?;
        let original = self.editor.buffer.text.clone();
        let pending = if let Some(input) = input {
            if crate::App::Submission::bashScript(&input).is_some() {
                return Err(Failure::new(
                    "session.busy",
                    "Submit Bash mode when the Session is idle",
                ));
            }
            let (input, skill) = crate::Skills::input(input, self.snapshot())?;
            let attachments = self.takeAttachments(&session);
            submission.prepare(
                SessionInputRequest {
                    compactionWindow: None,
                    whenOnline: None,
                    input,
                    priority,
                    skill,
                    attachments,
                },
                None,
            )?
        } else {
            submission
                .pending()?
                .ok_or_else(|| Failure::new("submission.empty", "No queued submission"))?
        };
        let mut words = original.split_whitespace();
        let typedCommand =
            words.next() == Some("/input") && matches!(words.next(), Some("send" | "retry"));
        let clearIf = if typedCommand {
            original
        } else {
            crate::Skills::draft(&pending.request.input, pending.request.skill.as_ref())
        };
        self.pending = true;
        let client = self.client.clone();
        self.jobs.spawn(async move {
            Reply {
                request: Request::Input(InputRequest::Sent(session, clearIf)),
                result: submission.submit(&client, &pending).await,
            }
        });
        Ok(())
    }
    pub(super) fn withdrawInput(&mut self, id: String) -> Result<()> {
        let session = self
            .session
            .clone()
            .ok_or_else(|| Failure::new("argument.session", "Select a Session"))?;
        self.persist()?;
        if !self.draft.InputWithdrawals.contains(&id) {
            let mut draft = self.draft.clone();
            draft.InputWithdrawals.push(id.clone());
            self.store.save(&draft)?;
            self.draft = draft;
        }
        self.spawn(
            Request::Input(InputRequest::Withdrawn(session.clone(), id.clone())),
            Command::Input(InputCommand::Withdraw { session, id }),
        );
        Ok(())
    }
    pub(super) fn inputReply(&mut self, request: InputRequest, value: Value) -> Result<()> {
        match request {
            InputRequest::Listed(session) => {
                if self.session.as_deref() == Some(&session) {
                    crate::Inputs::validateResponse("SessionInputList", &value, &session, None)?;
                    self.inputList = Some(value);
                }
            }
            InputRequest::Sent(session, original) => {
                crate::Inputs::validateResponse("SessionInput", &value, &session, None)?;
                if self.session.as_deref() == Some(&session) {
                    if self.editor.buffer.text == original {
                        self.editor.replace(String::new());
                        self.persist()?;
                    }
                    self.notice = self.locale.t(M::InputAccepted {
                        id: crate::Wire::text(&value, "id")?,
                    });
                }
            }
            InputRequest::JobNotice(session, job) => {
                crate::Inputs::validateResponse("SessionInput", &value, &session, None)?;
                if value["source"]["kind"] != "jobNotice" || value["source"]["taskId"] != job {
                    return Err(Failure::new(
                        "protocol.identity",
                        "Unexpected Job notification",
                    ));
                }
                if self.session.as_deref() == Some(&session) {
                    self.notice = self.locale.t(M::JobNoticeAccepted);
                }
            }
            InputRequest::Withdrawn(session, id) => {
                crate::Inputs::validateResponse("SessionInput", &value, &session, Some(&id))?;
                if value["state"] != "withdrawn" || value.get("source").is_some() {
                    return Err(Failure::new(
                        "protocol.invalid",
                        "Withdrawal was not confirmed",
                    ));
                }
                if self.session.as_deref() == Some(&session)
                    && !self.draft.RestoredInputs.contains(&id)
                {
                    let request: SessionInputRequest =
                        serde_json::from_value(value["request"].clone())
                            .map_err(|error| Failure::new("protocol.invalid", error.to_string()))?;
                    let text = crate::Skills::draft(&request.input, request.skill.as_ref());
                    let combined = if self.editor.buffer.text.is_empty() {
                        text.to_owned()
                    } else {
                        format!("{text}\n{}", self.editor.buffer.text)
                    };
                    if combined.len() > super::super::Editor::MAX_INPUT {
                        return Err(Failure::new(
                            "terminal.limit",
                            "Draft too large; retrieve withdrawn input by ID",
                        ));
                    }
                    // One atomic local record: restoration and deduplication survive a crash together.
                    let mut draft = self.draft.clone();
                    draft.Text = combined.clone();
                    draft.RestoredInputs.push(id.clone());
                    draft.InputWithdrawals.retain(|pending| pending != &id);
                    self.store.save(&draft)?;
                    self.draft = draft;
                    self.editor.replace(combined);
                    self.dialog = Dialog::None;
                } else if self.session.as_deref() == Some(&session) {
                    let mut draft = self.draft.clone();
                    draft.InputWithdrawals.retain(|pending| pending != &id);
                    self.store.save(&draft)?;
                    self.draft = draft;
                }
            }
        }
        Ok(())
    }
}
