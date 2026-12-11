//! Job UI state lives beside observation and composition, behind ClientPort.
use super::*;
impl App {
    pub(super) fn OpenActivity(&mut self, Id: String, Path: String) -> Result<()> {
        crate::Transport::Segment(&Id)?;
        crate::Activity::StepPath(&Path)?;
        self.TaskEpoch = self.TaskEpoch.wrapping_add(1);
        self.TaskId = Some(Id);
        self.ActivityPath = Some(Path);
        self.ActivityAfter = 0;
        self.Activity = None;
        self.DialogScroll = 0;
        self.Dialog = Dialog::Activity;
        self.RefreshTasks();
        Ok(())
    }
    pub(super) fn OpenTasks(&mut self) {
        self.TaskEpoch = self.TaskEpoch.wrapping_add(1);
        self.Dialog = Dialog::Tasks;
        self.TaskDetail = None;
        self.TaskId = None;
        self.TaskOutput = JobOutput::default();
        self.TaskBefore = None;
        self.TaskSelected = 0;
        self.DialogScroll = 0;
        self.RefreshTasks();
    }
    pub(super) fn OpenJob(&mut self, Id: String) {
        self.TaskEpoch = self.TaskEpoch.wrapping_add(1);
        self.Dialog = Dialog::Job;
        self.TaskDetail = None;
        self.TaskId = Some(Id);
        self.TaskOutput = JobOutput::default();
        self.DialogScroll = 0;
        self.RefreshTasks();
    }
    pub(super) fn RefreshTasks(&mut self) {
        if !self.Jobs.is_empty() {
            return;
        }
        let Some(Session) = self.Session.clone() else {
            return;
        };
        if matches!(self.Dialog, Dialog::Activity) {
            if let (Some(Id), Some(Path)) = (self.TaskId.clone(), self.ActivityPath.clone()) {
                self.Spawn(
                    Request::Activity(
                        Session.clone(),
                        Id.clone(),
                        Path.clone(),
                        self.ActivityAfter,
                        self.TaskEpoch,
                    ),
                    Command::Job(JobCommand::WorkflowActivity {
                        Session,
                        Id,
                        Path,
                        After: self.ActivityAfter,
                    }),
                );
            }
        } else if matches!(self.Dialog, Dialog::Tasks) {
            self.Spawn(
                Request::Tasks(Session.clone(), self.TaskEpoch),
                Command::Job(JobCommand::List {
                    Session,
                    Before: self.TaskBefore,
                }),
            );
        } else if matches!(self.Dialog, Dialog::Job)
            && let Some(Id) = self.TaskId.clone()
        {
            let Client = self.Client.clone();
            let Epoch = self.TaskEpoch;
            let After = self.TaskOutput.Cursor;
            self.Jobs.spawn(async move {
                let Result = async {
                    let View = Client
                        .Request(Command::Job(JobCommand::Get {
                            Session: Session.clone(),
                            Id: Id.clone(),
                        }))
                        .await?;
                    let Output = Client
                        .Request(Command::Job(JobCommand::Output {
                            Session: Session.clone(),
                            Id: Id.clone(),
                            After,
                        }))
                        .await?;
                    Ok(json!({"View":View,"Output":Output}))
                }
                .await;
                Reply {
                    Request: Request::Job(Session, Id, Epoch),
                    Result,
                }
            });
        }
    }
    pub(super) fn CancelJob(&mut self, Id: String) {
        if let Some(Session) = self.Session.clone() {
            self.Spawn(
                Request::JobChanged(Session.clone(), Id.clone()),
                Command::Job(JobCommand::Cancel { Session, Id }),
            );
        }
    }
    pub(super) fn ResumeWorkflow(&mut self, Id: String) {
        if !self.Jobs.is_empty() {
            return;
        }
        if let Some(Session) = self.Session.clone() {
            self.Spawn(
                Request::JobChanged(Session.clone(), Id.clone()),
                Command::Job(JobCommand::ResumeWorkflow { Session, Id }),
            );
        }
    }
    pub(super) fn TaskReply(&mut self, Request: Request, Value: Value) -> Result<()> {
        match Request {
            Request::Activity(Session, Id, Path, After, Epoch)
                if self.Session.as_deref() == Some(&Session)
                    && self.TaskId.as_deref() == Some(&Id)
                    && self.ActivityPath.as_deref() == Some(&Path)
                    && self.TaskEpoch == Epoch
                    && matches!(self.Dialog, Dialog::Activity) =>
            {
                crate::Activity::Validate(&Value, &Path, After)?;
                self.Activity = Some(Value);
            }
            Request::Tasks(Session, Epoch)
                if self.Session.as_deref() == Some(&Session) && self.TaskEpoch == Epoch =>
            {
                ValidateDocument("JobList", &Value)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                let List = Value["Items"].as_array().expect("Validated jobs");
                if List.iter().any(|Job| Job["SessionId"] != Session) {
                    return Err(Failure::New(
                        "Protocol.Identity",
                        "Job belongs to another Session",
                    ));
                }
                self.TaskList = List.clone();
                self.TaskSelected = self.TaskSelected.min(List.len().saturating_sub(1));
                self.TaskNext = Value["NextCursor"]
                    .as_str()
                    .and_then(|Cursor| Cursor.parse().ok());
            }
            Request::Job(Session, Id, Epoch)
                if self.Session.as_deref() == Some(&Session)
                    && self.TaskId.as_deref() == Some(&Id)
                    && self.TaskEpoch == Epoch =>
            {
                ValidateDocument("JobView", &Value["View"])
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                ValidateDocument("JobOutputPage", &Value["Output"])
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                let Page: ArmillaryProtocol::JobOutputPage = crate::Wire::Decode(&Value["Output"])?;
                if Value["View"]["Summary"]["SessionId"] != Session
                    || Value["View"]["Summary"]["Id"] != Id
                    || Page.JobId != Id
                {
                    return Err(Failure::New(
                        "Protocol.Identity",
                        "Job response identity differs",
                    ));
                }
                let InvalidCursor =
                    || Failure::New("Protocol.Invalid", "Invalid job output cursor");
                let Old = self.TaskOutput.Cursor;
                let mut Expected = Old;
                let mut Fresh = Vec::new();
                for Chunk in Page.Entries {
                    let Sequence = Chunk.Sequence.parse::<u64>().map_err(|_| InvalidCursor())?;
                    if Sequence <= Old {
                        continue;
                    }
                    if Sequence != Expected + 1 {
                        return Err(Failure::New("Events.Gap", "Job output gap"));
                    }
                    Expected = Sequence;
                    Fresh.push(Chunk);
                }
                if Page
                    .NextCursor
                    .parse::<u64>()
                    .map_err(|_| InvalidCursor())?
                    != Expected
                {
                    return Err(Failure::New(
                        "Protocol.Invalid",
                        "Job output cursor differs",
                    ));
                }
                self.TaskOutput.Entries.extend(Fresh);
                self.TaskOutput.Cursor = Expected;
                self.TaskOutput.Complete = Page.Complete;
                self.TaskOutput.Truncated = Page.Truncated;
                self.TaskDetail = Some(Value["View"].clone());
                if Page.HasMore {
                    self.RefreshTasks();
                }
            }
            Request::JobChanged(Session, Id) if self.Session.as_deref() == Some(&Session) => {
                ValidateDocument("JobView", &Value)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                if Value["Summary"]["Id"] != Id || Value["Summary"]["SessionId"] != Session {
                    return Err(Failure::New(
                        "Protocol.Identity",
                        "Job mutation identity differs",
                    ));
                }
                self.RefreshTasks();
            }
            _ => {}
        }
        Ok(())
    }
    pub(super) fn TaskKey(&mut self, Key: KeyCode) {
        match self.Dialog {
            Dialog::Activity => match Key {
                KeyCode::Char('a') => {
                    if let Some(Approval) = self
                        .Activity
                        .as_ref()
                        .and_then(|Page| Page["Items"].as_array())
                        .and_then(|Items| {
                            Items
                                .iter()
                                .find(|Item| Item["Approval"]["Status"] == "Pending")
                        })
                        .map(|Item| Item["Approval"].clone())
                    {
                        self.OpenApproval(Approval);
                    }
                }
                KeyCode::Char('r') => {
                    self.TaskEpoch = self.TaskEpoch.wrapping_add(1);
                    self.ActivityAfter = 0;
                    self.Activity = None;
                    self.DialogScroll = 0;
                    self.RefreshTasks();
                }
                KeyCode::Char('n') => {
                    if let Some(Page) = &self.Activity
                        && Page["Complete"] == false
                        && let Some(After) = Page["NextCursor"]
                            .as_str()
                            .and_then(|Cursor| Cursor.parse().ok())
                    {
                        self.TaskEpoch = self.TaskEpoch.wrapping_add(1);
                        self.ActivityAfter = After;
                        self.Activity = None;
                        self.DialogScroll = 0;
                        self.RefreshTasks();
                    }
                }
                _ => {}
            },
            Dialog::Tasks => match Key {
                KeyCode::Up => self.TaskSelected = self.TaskSelected.saturating_sub(1),
                KeyCode::Down => {
                    self.TaskSelected =
                        (self.TaskSelected + 1).min(self.TaskList.len().saturating_sub(1))
                }
                // Opening a Job acts on the list as shown, whether or not a
                // refresh is in flight; a reply to that refresh carries the
                // epoch this leaves behind and is ignored.
                KeyCode::Enter => {
                    if let Some(Id) = self
                        .TaskList
                        .get(self.TaskSelected)
                        .and_then(|Job| Job["Id"].as_str())
                        .map(str::to_owned)
                    {
                        self.OpenJob(Id);
                    }
                }
                KeyCode::Char('n') if self.Jobs.is_empty() => {
                    if let Some(Next) = self.TaskNext {
                        self.TaskBefore = Some(Next);
                        self.TaskSelected = 0;
                        self.RefreshTasks();
                    }
                }
                KeyCode::Char('r') if self.Jobs.is_empty() => self.OpenTasks(),
                _ => {}
            },
            Dialog::Job => match Key {
                KeyCode::Char('t') => {
                    if self
                        .TaskDetail
                        .as_ref()
                        .is_some_and(|Detail| Detail["Summary"]["Kind"] == "Terminal")
                        && let Some(Id) = self.TaskId.clone()
                        && let Err(Error) = self.OpenTerminal(Id)
                    {
                        self.Report(Error);
                    }
                }
                KeyCode::Char('r') if self.Jobs.is_empty() => {
                    if let Some(Detail) = &self.TaskDetail
                        && Detail["Summary"]["Kind"] == "Escapement"
                        && matches!(
                            Detail["Summary"]["State"].as_str(),
                            Some("Failed" | "Interrupted")
                        )
                        && Detail["Summary"]["CancelRequested"] == false
                        && let Some(Id) = self.TaskId.clone()
                    {
                        self.ResumeWorkflow(Id);
                    }
                }
                KeyCode::Char('b') => self.Dialog = Dialog::Tasks,
                KeyCode::Char('c') if self.Jobs.is_empty() => {
                    if let Some(Id) = self.TaskId.clone() {
                        self.Dialog = Dialog::CancelJob(Id);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[tokio::test]
    async fn ActivityApprovalRemainsActionableDuringObservationRequests() {
        let Temp = tempfile::tempdir().unwrap();
        let Token = Temp.path().join("token");
        crate::Durable::ReplaceFile(&Token, b"Fixture").unwrap();
        let Client = ClientPort::ConnectRemote("http://127.0.0.1:1", &Token)
            .await
            .unwrap();
        let mut App = App::NewIn(
            Client,
            "en",
            "Test",
            "Fixture",
            Keys::Load(None).unwrap(),
            Temp.path().join("drafts"),
            None,
        )
        .unwrap();
        App.Editor.Insert("unsent draft");
        App.Dialog = Dialog::Activity;
        App.Activity = Some(
            json!({"Items":[{"Approval":{"Id":"owned","Status":"Pending","Call":{"Id":"Call","Name":"Write","Arguments":{}}}}]}),
        );
        App.Jobs.spawn(std::future::pending::<Reply>());
        App.TaskKey(KeyCode::Char('a'));
        assert!(matches!(App.Dialog, Dialog::Approval(_)));
        App.Key(KeyEvent::new(
            KeyCode::Char('a'),
            crossterm::event::KeyModifiers::NONE,
        ))
        .unwrap();
        assert!(matches!(App.Dialog, Dialog::None));
        assert_eq!(App.Jobs.len(), 2);
        assert_eq!(App.Editor.Buffer.Text, "unsent draft");
    }
    #[tokio::test]
    async fn ReopenedJobIgnoresLateOutputAndPreservesComposer() {
        let Temp = tempfile::tempdir().unwrap();
        let Token = Temp.path().join("token");
        crate::Durable::ReplaceFile(&Token, b"Fixture").unwrap();
        let Client = ClientPort::ConnectRemote("http://127.0.0.1:1", &Token)
            .await
            .unwrap();
        let mut App = App::NewIn(
            Client,
            "zh-Hans",
            "Test",
            "Fixture",
            Keys::Load(None).unwrap(),
            Temp.path().join("drafts"),
            None,
        )
        .unwrap();
        App.Session = Some("s".into());
        App.TaskId = Some("same-job".into());
        App.TaskEpoch = 2;
        App.Editor.Insert("unsent 草稿");
        // Old request may be malformed or start after an obsolete cursor. Ignore
        // the entire response before validating it against the newly opened view.
        App.TaskReply(
            Request::Job("s".into(), "same-job".into(), 1),
            json!({"Output":{"Entries":[{"Sequence":"9"}]}}),
        )
        .unwrap();
        assert_eq!(App.TaskOutput.Cursor, 0);
        assert!(App.TaskOutput.Entries.is_empty());
        assert!(App.TaskDetail.is_none());
        assert_eq!(App.Editor.Buffer.Text, "unsent 草稿");
        App.TaskReply(
            Request::Tasks("other-session".into(), 2),
            json!({"wrong":true}),
        )
        .unwrap();
        assert!(App.TaskList.is_empty());
    }
    fn Summary(Id: &str) -> Value {
        json!({"Id":Id,"SessionId":"s","RunId":"r","CallId":"c","Kind":"exec","State":"Running","CreatedAt":"now","UpdatedAt":"now","OutputCursor":"0","OutputTruncated":false,"CancelRequested":false})
    }
    async fn Fixture(Directory: &std::path::Path) -> App {
        let Token = Directory.join("token");
        crate::Durable::ReplaceFile(&Token, b"Fixture").unwrap();
        let Client = ClientPort::ConnectRemote("http://127.0.0.1:1", &Token)
            .await
            .unwrap();
        App::NewIn(
            Client,
            "en",
            "Test",
            "Fixture",
            Keys::Load(None).unwrap(),
            Directory.join("drafts"),
            None,
        )
        .unwrap()
    }
    #[tokio::test]
    async fn EnterOpensTheShownJobWhileARefreshIsInFlight() {
        let Temp = tempfile::tempdir().unwrap();
        let mut App = Fixture(Temp.path()).await;
        App.Session = Some("s".into());
        App.Dialog = Dialog::Tasks;
        App.TaskList = vec![Summary("First"), Summary("Second")];
        App.TaskSelected = 1;
        let Epoch = App.TaskEpoch;
        // A list refresh that has not been answered yet.
        App.Jobs.spawn(std::future::pending::<Reply>());
        App.TaskKey(KeyCode::Enter);
        assert!(matches!(App.Dialog, Dialog::Job));
        assert_eq!(App.TaskId.as_deref(), Some("Second"));
        // The answer to the refresh that was in flight belongs to the list
        // that was left and changes nothing.
        App.TaskReply(
            Request::Tasks("s".into(), Epoch),
            json!({"Items":[Summary("other")]}),
        )
        .unwrap();
        assert!(matches!(App.Dialog, Dialog::Job));
        assert_eq!(App.TaskId.as_deref(), Some("Second"));
        assert_eq!(App.TaskList.len(), 2);
    }
    #[tokio::test]
    async fn SessionListWithARowLackingARequiredFieldIsAFaultAndKeepsTheShownList() {
        let Temp = tempfile::tempdir().unwrap();
        let mut App = Fixture(Temp.path()).await;
        let Session = json!({"Id":"s","State":"Active","Recipe":{"Id":"Agent","Revision":1},"WorkspaceId":"w","CreatedAt":"now","Cursor":"1","Lifetime":"Persistent","Activity":"Idle"});
        App.Reply(Reply {
            Request: Request::Sessions,
            Result: Ok(json!([Session])),
        })
        .unwrap();
        assert_eq!(App.Sessions.len(), 1);
        assert_eq!(App.Sessions[0].Id, "s");
        for Member in ["Id", "State", "WorkspaceId"] {
            let mut Incomplete = Session.clone();
            Incomplete.as_object_mut().unwrap().remove(Member);
            let Fault = App
                .Reply(Reply {
                    Request: Request::Sessions,
                    Result: Ok(json!([Incomplete])),
                })
                .unwrap_err();
            assert_eq!(Fault.Code, "Protocol.Invalid", "{Member}");
            assert_eq!(App.Sessions.len(), 1);
        }
    }
    #[tokio::test]
    async fn CronDecisionWithoutAnActionIsRefusedBeforeAnyRequest() {
        let Temp = tempfile::tempdir().unwrap();
        let mut App = Fixture(Temp.path()).await;
        App.Session = Some("s".into());
        let Fault = App.CronCommand("Decide", "Cron", None).unwrap_err();
        assert_eq!(Fault.Code, "Argument.Missing");
        assert!(App.Jobs.is_empty());
        App.CronCommand("Decide", "Cron", Some("Run")).unwrap();
        assert_eq!(App.Jobs.len(), 1);
    }
    #[tokio::test]
    async fn ASnapshotOfAnotherSessionIsAnIdentityFault() {
        let Temp = tempfile::tempdir().unwrap();
        let App = Fixture(Temp.path()).await;
        let Snapshot = json!({"Session":{"Id":"s","State":"Active","Recipe":{"Id":"Agent","Revision":1},"WorkspaceId":"w","CreatedAt":"now","Cursor":"1","Lifetime":"Persistent","Activity":"Idle"},"Cursor":"1","Messages":[],"Runs":[],"Approvals":[]});
        assert!(App.Snapshot().is_none());
        // A followed Session takes no snapshot of another one.
        let (mut Projection, Cursor) = SessionProjection::New(Snapshot.clone(), "s").unwrap();
        assert_eq!(Cursor, 1);
        let mut Other = Snapshot;
        Other["Session"]["Id"] = json!("t");
        let Fault = Projection
            .Apply(Update::Snapshot(Other), &App.Locale, &App.Tools)
            .unwrap_err();
        assert_eq!(Fault.Code, "Protocol.Identity");
        assert_eq!(Projection.State.SessionId(), "s");
    }
    #[tokio::test]
    async fn EnterOnAnEmptyJobListDoesNothing() {
        let Temp = tempfile::tempdir().unwrap();
        let mut App = Fixture(Temp.path()).await;
        App.Session = Some("s".into());
        App.Dialog = Dialog::Tasks;
        for InFlight in [false, true] {
            if InFlight {
                App.Jobs.spawn(std::future::pending::<Reply>());
            }
            App.TaskKey(KeyCode::Enter);
            assert!(matches!(App.Dialog, Dialog::Tasks));
            assert!(App.TaskId.is_none());
        }
    }
    #[tokio::test]
    async fn JobOutputWithAMalformedCursorIsAFaultAndLeavesTheOutputUntouched() {
        let Temp = tempfile::tempdir().unwrap();
        let mut App = Fixture(Temp.path()).await;
        App.Session = Some("s".into());
        App.TaskId = Some("Job".into());
        let View = json!({"Summary":Summary("Job"),"Preview":{"Kind":"Job","Digest":"0".repeat(64),"Job":{"Kind":"exec","ExecutorDigest":"e","SideEffect":"None","Input":{},"Prepared":{},"TimeoutSeconds":1,"OutputLimitBytes":1}}});
        let Page = |Entries: Value, Next: &str| json!({"View":View,"Output":{"JobId":"Job","NextCursor":Next,"Entries":Entries,"HasMore":false,"Complete":true,"Truncated":false}});
        let Reply = |App: &mut App, Value: Value| {
            App.TaskReply(Request::Job("s".into(), "Job".into(), App.TaskEpoch), Value)
        };
        Reply(
            &mut App,
            Page(json!([{"Sequence":"1","Stream":"Stdout","Text":"a"}]), "1"),
        )
        .unwrap();
        assert_eq!(App.TaskOutput.Cursor, 1);
        let mut Missing = Page(json!([]), "1");
        Missing["Output"]
            .as_object_mut()
            .unwrap()
            .remove("NextCursor");
        assert_eq!(
            Reply(&mut App, Missing).unwrap_err().Code,
            "Protocol.Invalid"
        );
        // A page whose cursor disagrees with its chunks adds none of them.
        let Disagreeing = Page(json!([{"Sequence":"2","Stream":"Stdout","Text":"b"}]), "5");
        assert_eq!(
            Reply(&mut App, Disagreeing).unwrap_err().Code,
            "Protocol.Invalid"
        );
        assert_eq!(App.TaskOutput.Cursor, 1);
        assert_eq!(App.TaskOutput.Entries.len(), 1);
    }
}
