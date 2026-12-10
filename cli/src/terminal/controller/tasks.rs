//! Job UI state lives beside observation and composition, behind ClientPort.
use super::*;
impl App {
    pub(super) fn openActivity(&mut self, id: String, path: String) -> Result<()> {
        crate::transport::segment(&id)?;
        crate::activity::stepPath(&path)?;
        self.taskEpoch = self.taskEpoch.wrapping_add(1);
        self.taskId = Some(id);
        self.activityPath = Some(path);
        self.activityAfter = 0;
        self.activity = None;
        self.dialogScroll = 0;
        self.dialog = Dialog::Activity;
        self.refreshTasks();
        Ok(())
    }
    pub(super) fn openTasks(&mut self) {
        self.taskEpoch = self.taskEpoch.wrapping_add(1);
        self.dialog = Dialog::Tasks;
        self.taskDetail = None;
        self.taskId = None;
        self.taskOutput = JobOutput::default();
        self.taskBefore = None;
        self.taskSelected = 0;
        self.dialogScroll = 0;
        self.refreshTasks();
    }
    pub(super) fn openJob(&mut self, id: String) {
        self.taskEpoch = self.taskEpoch.wrapping_add(1);
        self.dialog = Dialog::Job;
        self.taskDetail = None;
        self.taskId = Some(id);
        self.taskOutput = JobOutput::default();
        self.dialogScroll = 0;
        self.refreshTasks();
    }
    pub(super) fn refreshTasks(&mut self) {
        if !self.jobs.is_empty() {
            return;
        }
        let Some(session) = self.session.clone() else {
            return;
        };
        if matches!(self.dialog, Dialog::Activity) {
            if let (Some(id), Some(path)) = (self.taskId.clone(), self.activityPath.clone()) {
                self.spawn(
                    Request::Activity(
                        session.clone(),
                        id.clone(),
                        path.clone(),
                        self.activityAfter,
                        self.taskEpoch,
                    ),
                    Command::Job(JobCommand::WorkflowActivity {
                        session,
                        id,
                        path,
                        after: self.activityAfter,
                    }),
                );
            }
        } else if matches!(self.dialog, Dialog::Tasks) {
            self.spawn(
                Request::Tasks(session.clone(), self.taskEpoch),
                Command::Job(JobCommand::List {
                    session,
                    before: self.taskBefore,
                }),
            );
        } else if matches!(self.dialog, Dialog::Job)
            && let Some(id) = self.taskId.clone()
        {
            let client = self.client.clone();
            let epoch = self.taskEpoch;
            let after = self.taskOutput.cursor;
            self.jobs.spawn(async move {
                let result = async {
                    let view = client
                        .request(Command::Job(JobCommand::Get {
                            session: session.clone(),
                            id: id.clone(),
                        }))
                        .await?;
                    let output = client
                        .request(Command::Job(JobCommand::Output {
                            session: session.clone(),
                            id: id.clone(),
                            after,
                        }))
                        .await?;
                    Ok(json!({"view":view,"output":output}))
                }
                .await;
                Reply {
                    request: Request::Job(session, id, epoch),
                    result,
                }
            });
        }
    }
    pub(super) fn cancelJob(&mut self, id: String) {
        if let Some(session) = self.session.clone() {
            self.spawn(
                Request::JobChanged(session.clone(), id.clone()),
                Command::Job(JobCommand::Cancel { session, id }),
            );
        }
    }
    pub(super) fn resumeWorkflow(&mut self, id: String) {
        if !self.jobs.is_empty() {
            return;
        }
        if let Some(session) = self.session.clone() {
            self.spawn(
                Request::JobChanged(session.clone(), id.clone()),
                Command::Job(JobCommand::ResumeWorkflow { session, id }),
            );
        }
    }
    pub(super) fn taskReply(&mut self, request: Request, value: Value) -> Result<()> {
        match request {
            Request::Activity(session, id, path, after, epoch)
                if self.session.as_deref() == Some(&session)
                    && self.taskId.as_deref() == Some(&id)
                    && self.activityPath.as_deref() == Some(&path)
                    && self.taskEpoch == epoch
                    && matches!(self.dialog, Dialog::Activity) =>
            {
                crate::activity::validate(&value, &path, after)?;
                self.activity = Some(value);
            }
            Request::Tasks(session, epoch)
                if self.session.as_deref() == Some(&session) && self.taskEpoch == epoch =>
            {
                validate("JobList", &value)
                    .map_err(|error| Failure::new("protocol.invalid", error))?;
                let list = value["items"].as_array().expect("Validated jobs");
                if list.iter().any(|job| job["sessionId"] != session) {
                    return Err(Failure::new(
                        "protocol.identity",
                        "Job belongs to another Session",
                    ));
                }
                self.taskList = list.clone();
                self.taskSelected = self.taskSelected.min(list.len().saturating_sub(1));
                self.taskNext = value["nextCursor"]
                    .as_str()
                    .and_then(|cursor| cursor.parse().ok());
            }
            Request::Job(session, id, epoch)
                if self.session.as_deref() == Some(&session)
                    && self.taskId.as_deref() == Some(&id)
                    && self.taskEpoch == epoch =>
            {
                validate("JobView", &value["view"])
                    .map_err(|error| Failure::new("protocol.invalid", error))?;
                validate("JobOutputPage", &value["output"])
                    .map_err(|error| Failure::new("protocol.invalid", error))?;
                let page: armillaryProtocol::JobOutputPage = crate::wire::decode(&value["output"])?;
                if value["view"]["summary"]["sessionId"] != session
                    || value["view"]["summary"]["id"] != id
                    || page.jobId != id
                {
                    return Err(Failure::new(
                        "protocol.identity",
                        "Job response identity differs",
                    ));
                }
                let invalidCursor =
                    || Failure::new("protocol.invalid", "Invalid job output cursor");
                let old = self.taskOutput.cursor;
                let mut expected = old;
                let mut fresh = Vec::new();
                for chunk in page.entries {
                    let sequence = chunk.sequence.parse::<u64>().map_err(|_| invalidCursor())?;
                    if sequence <= old {
                        continue;
                    }
                    if sequence != expected + 1 {
                        return Err(Failure::new("events.gap", "Job output gap"));
                    }
                    expected = sequence;
                    fresh.push(chunk);
                }
                if page
                    .nextCursor
                    .parse::<u64>()
                    .map_err(|_| invalidCursor())?
                    != expected
                {
                    return Err(Failure::new(
                        "protocol.invalid",
                        "Job output cursor differs",
                    ));
                }
                self.taskOutput.entries.extend(fresh);
                self.taskOutput.cursor = expected;
                self.taskOutput.complete = page.complete;
                self.taskOutput.truncated = page.truncated;
                self.taskDetail = Some(value["view"].clone());
                if page.hasMore {
                    self.refreshTasks();
                }
            }
            Request::JobChanged(session, id) if self.session.as_deref() == Some(&session) => {
                validate("JobView", &value)
                    .map_err(|error| Failure::new("protocol.invalid", error))?;
                if value["summary"]["id"] != id || value["summary"]["sessionId"] != session {
                    return Err(Failure::new(
                        "protocol.identity",
                        "Job mutation identity differs",
                    ));
                }
                self.refreshTasks();
            }
            _ => {}
        }
        Ok(())
    }
    pub(super) fn taskKey(&mut self, key: KeyCode) {
        match self.dialog {
            Dialog::Activity => match key {
                KeyCode::Char('a') => {
                    if let Some(approval) = self
                        .activity
                        .as_ref()
                        .and_then(|page| page["items"].as_array())
                        .and_then(|items| {
                            items
                                .iter()
                                .find(|item| item["approval"]["status"] == "pending")
                        })
                        .map(|item| item["approval"].clone())
                    {
                        self.dialog = Dialog::Approval(approval);
                        self.dialogScroll = 0;
                    }
                }
                KeyCode::Char('r') => {
                    self.taskEpoch = self.taskEpoch.wrapping_add(1);
                    self.activityAfter = 0;
                    self.activity = None;
                    self.dialogScroll = 0;
                    self.refreshTasks();
                }
                KeyCode::Char('n') => {
                    if let Some(page) = &self.activity
                        && page["complete"] == false
                        && let Some(after) = page["nextCursor"]
                            .as_str()
                            .and_then(|cursor| cursor.parse().ok())
                    {
                        self.taskEpoch = self.taskEpoch.wrapping_add(1);
                        self.activityAfter = after;
                        self.activity = None;
                        self.dialogScroll = 0;
                        self.refreshTasks();
                    }
                }
                _ => {}
            },
            Dialog::Tasks => match key {
                KeyCode::Up => self.taskSelected = self.taskSelected.saturating_sub(1),
                KeyCode::Down => {
                    self.taskSelected =
                        (self.taskSelected + 1).min(self.taskList.len().saturating_sub(1))
                }
                // Opening a Job acts on the list as shown, whether or not a
                // refresh is in flight; a reply to that refresh carries the
                // epoch this leaves behind and is ignored.
                KeyCode::Enter => {
                    if let Some(id) = self
                        .taskList
                        .get(self.taskSelected)
                        .and_then(|job| job["id"].as_str())
                        .map(str::to_owned)
                    {
                        self.openJob(id);
                    }
                }
                KeyCode::Char('n') if self.jobs.is_empty() => {
                    if let Some(next) = self.taskNext {
                        self.taskBefore = Some(next);
                        self.taskSelected = 0;
                        self.refreshTasks();
                    }
                }
                KeyCode::Char('r') if self.jobs.is_empty() => self.openTasks(),
                _ => {}
            },
            Dialog::Job => match key {
                KeyCode::Char('t') => {
                    if self
                        .taskDetail
                        .as_ref()
                        .is_some_and(|detail| detail["summary"]["kind"] == "terminal")
                        && let Some(id) = self.taskId.clone()
                        && let Err(error) = self.openTerminal(id)
                    {
                        self.report(error);
                    }
                }
                KeyCode::Char('r') if self.jobs.is_empty() => {
                    if let Some(detail) = &self.taskDetail
                        && detail["summary"]["kind"] == "escapement"
                        && matches!(
                            detail["summary"]["state"].as_str(),
                            Some("failed" | "interrupted")
                        )
                        && detail["summary"]["cancelRequested"] == false
                        && let Some(id) = self.taskId.clone()
                    {
                        self.resumeWorkflow(id);
                    }
                }
                KeyCode::Char('b') => self.dialog = Dialog::Tasks,
                KeyCode::Char('c') if self.jobs.is_empty() => {
                    if let Some(id) = self.taskId.clone() {
                        self.dialog = Dialog::CancelJob(id);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn activityApprovalRemainsActionableDuringObservationRequests() {
        let temp = tempfile::tempdir().unwrap();
        let token = temp.path().join("token");
        std::fs::write(&token, "fixture").unwrap();
        std::fs::set_permissions(&token, std::os::unix::fs::PermissionsExt::from_mode(0o600))
            .unwrap();
        let client = ClientPort::remote("http://127.0.0.1:1", &token)
            .await
            .unwrap();
        let mut app = App::newIn(
            client,
            "en",
            "test",
            "fixture",
            Keys::load(None).unwrap(),
            temp.path().join("drafts"),
            None,
        )
        .unwrap();
        app.editor.insert("unsent draft");
        app.dialog = Dialog::Activity;
        app.activity = Some(
            json!({"items":[{"approval":{"id":"owned","status":"pending","call":{"id":"call","name":"Write","arguments":{}}}}]}),
        );
        app.jobs.spawn(std::future::pending::<Reply>());
        app.taskKey(KeyCode::Char('a'));
        assert!(matches!(app.dialog, Dialog::Approval(_)));
        app.key(KeyEvent::new(
            KeyCode::Char('a'),
            crossterm::event::KeyModifiers::NONE,
        ))
        .unwrap();
        assert!(matches!(app.dialog, Dialog::None));
        assert_eq!(app.jobs.len(), 2);
        assert_eq!(app.editor.buffer.text, "unsent draft");
    }
    #[tokio::test]
    async fn reopenedJobIgnoresLateOutputAndPreservesComposer() {
        let temp = tempfile::tempdir().unwrap();
        let token = temp.path().join("token");
        std::fs::write(&token, "fixture").unwrap();
        std::fs::set_permissions(&token, std::os::unix::fs::PermissionsExt::from_mode(0o600))
            .unwrap();
        let client = ClientPort::remote("http://127.0.0.1:1", &token)
            .await
            .unwrap();
        let mut app = App::newIn(
            client,
            "zh-Hans",
            "test",
            "fixture",
            Keys::load(None).unwrap(),
            temp.path().join("drafts"),
            None,
        )
        .unwrap();
        app.session = Some("s".into());
        app.taskId = Some("same-job".into());
        app.taskEpoch = 2;
        app.editor.insert("unsent 草稿");
        // Old request may be malformed or start after an obsolete cursor. Ignore
        // the entire response before validating it against the newly opened view.
        app.taskReply(
            Request::Job("s".into(), "same-job".into(), 1),
            json!({"output":{"entries":[{"sequence":"9"}]}}),
        )
        .unwrap();
        assert_eq!(app.taskOutput.cursor, 0);
        assert!(app.taskOutput.entries.is_empty());
        assert!(app.taskDetail.is_none());
        assert_eq!(app.editor.buffer.text, "unsent 草稿");
        app.taskReply(
            Request::Tasks("other-session".into(), 2),
            json!({"wrong":true}),
        )
        .unwrap();
        assert!(app.taskList.is_empty());
    }
    fn summary(id: &str) -> Value {
        json!({"id":id,"sessionId":"s","runId":"r","callId":"c","kind":"exec","state":"running","createdAt":"now","updatedAt":"now","outputCursor":"0","outputTruncated":false,"cancelRequested":false})
    }
    async fn fixture(directory: &std::path::Path) -> App {
        let token = directory.join("token");
        std::fs::write(&token, "fixture").unwrap();
        std::fs::set_permissions(&token, std::os::unix::fs::PermissionsExt::from_mode(0o600))
            .unwrap();
        let client = ClientPort::remote("http://127.0.0.1:1", &token)
            .await
            .unwrap();
        App::newIn(
            client,
            "en",
            "test",
            "fixture",
            Keys::load(None).unwrap(),
            directory.join("drafts"),
            None,
        )
        .unwrap()
    }
    #[tokio::test]
    async fn enterOpensTheShownJobWhileARefreshIsInFlight() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = fixture(temp.path()).await;
        app.session = Some("s".into());
        app.dialog = Dialog::Tasks;
        app.taskList = vec![summary("first"), summary("second")];
        app.taskSelected = 1;
        let epoch = app.taskEpoch;
        // A list refresh that has not been answered yet.
        app.jobs.spawn(std::future::pending::<Reply>());
        app.taskKey(KeyCode::Enter);
        assert!(matches!(app.dialog, Dialog::Job));
        assert_eq!(app.taskId.as_deref(), Some("second"));
        // The answer to the refresh that was in flight belongs to the list
        // that was left and changes nothing.
        app.taskReply(
            Request::Tasks("s".into(), epoch),
            json!({"items":[summary("other")]}),
        )
        .unwrap();
        assert!(matches!(app.dialog, Dialog::Job));
        assert_eq!(app.taskId.as_deref(), Some("second"));
        assert_eq!(app.taskList.len(), 2);
    }
    #[tokio::test]
    async fn sessionListWithARowLackingARequiredFieldIsAFaultAndKeepsTheShownList() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = fixture(temp.path()).await;
        let session = json!({"id":"s","state":"active","recipe":{"id":"agent","revision":1},"workspaceId":"w","createdAt":"now","cursor":"1","lifetime":"persistent","activity":"idle"});
        app.reply(Reply {
            request: Request::Sessions,
            result: Ok(json!([session])),
        })
        .unwrap();
        assert_eq!(app.sessions.len(), 1);
        assert_eq!(app.sessions[0].id, "s");
        for member in ["id", "state", "workspaceId"] {
            let mut incomplete = session.clone();
            incomplete.as_object_mut().unwrap().remove(member);
            let fault = app
                .reply(Reply {
                    request: Request::Sessions,
                    result: Ok(json!([incomplete])),
                })
                .unwrap_err();
            assert_eq!(fault.code, "protocol.invalid", "{member}");
            assert_eq!(app.sessions.len(), 1);
        }
    }
    #[tokio::test]
    async fn cronDecisionWithoutAnActionIsRefusedBeforeAnyRequest() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = fixture(temp.path()).await;
        app.session = Some("s".into());
        let fault = app.cronCommand("decide", "cron", None).unwrap_err();
        assert_eq!(fault.code, "argument.missing");
        assert!(app.jobs.is_empty());
        app.cronCommand("decide", "cron", Some("run")).unwrap();
        assert_eq!(app.jobs.len(), 1);
    }
    #[tokio::test]
    async fn aSnapshotOfAnotherSessionIsAnIdentityFault() {
        let temp = tempfile::tempdir().unwrap();
        let app = fixture(temp.path()).await;
        let snapshot = json!({"session":{"id":"s","state":"active","recipe":{"id":"agent","revision":1},"workspaceId":"w","createdAt":"now","cursor":"1","lifetime":"persistent","activity":"idle"},"cursor":"1","messages":[],"runs":[],"approvals":[]});
        assert!(app.snapshot().is_none());
        // A followed Session takes no snapshot of another one.
        let (mut projection, cursor) = SessionProjection::new(snapshot.clone(), "s").unwrap();
        assert_eq!(cursor, 1);
        let mut other = snapshot;
        other["session"]["id"] = json!("t");
        let fault = projection
            .apply(Update::Snapshot(other), &app.locale, &app.tools)
            .unwrap_err();
        assert_eq!(fault.code, "protocol.identity");
        assert_eq!(projection.session(), "s");
    }
    #[tokio::test]
    async fn enterOnAnEmptyJobListDoesNothing() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = fixture(temp.path()).await;
        app.session = Some("s".into());
        app.dialog = Dialog::Tasks;
        for inFlight in [false, true] {
            if inFlight {
                app.jobs.spawn(std::future::pending::<Reply>());
            }
            app.taskKey(KeyCode::Enter);
            assert!(matches!(app.dialog, Dialog::Tasks));
            assert!(app.taskId.is_none());
        }
    }
    #[tokio::test]
    async fn jobOutputWithAMalformedCursorIsAFaultAndLeavesTheOutputUntouched() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = fixture(temp.path()).await;
        app.session = Some("s".into());
        app.taskId = Some("job".into());
        let view = json!({"summary":summary("job"),"preview":{"kind":"job","digest":"0".repeat(64),"job":{"kind":"exec","executorDigest":"e","sideEffect":"none","input":{},"prepared":{},"timeoutSeconds":1,"outputLimitBytes":1}}});
        let page = |entries: Value, next: &str| json!({"view":view,"output":{"jobId":"job","nextCursor":next,"entries":entries,"hasMore":false,"complete":true,"truncated":false}});
        let reply = |app: &mut App, value: Value| {
            app.taskReply(Request::Job("s".into(), "job".into(), app.taskEpoch), value)
        };
        reply(
            &mut app,
            page(json!([{"sequence":"1","stream":"stdout","text":"a"}]), "1"),
        )
        .unwrap();
        assert_eq!(app.taskOutput.cursor, 1);
        let mut missing = page(json!([]), "1");
        missing["output"]
            .as_object_mut()
            .unwrap()
            .remove("nextCursor");
        assert_eq!(
            reply(&mut app, missing).unwrap_err().code,
            "protocol.invalid"
        );
        // A page whose cursor disagrees with its chunks adds none of them.
        let disagreeing = page(json!([{"sequence":"2","stream":"stdout","text":"b"}]), "5");
        assert_eq!(
            reply(&mut app, disagreeing).unwrap_err().code,
            "protocol.invalid"
        );
        assert_eq!(app.taskOutput.cursor, 1);
        assert_eq!(app.taskOutput.entries.len(), 1);
    }
}
