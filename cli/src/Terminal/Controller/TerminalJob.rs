use super::*;
use crate::TerminalJob::{self as model, Intent, Screen::Screen};

pub(crate) struct Panel {
    pub Session: String,
    FromJob: bool,
    pub Job: String,
    pub Epoch: u64,
    Parser: Option<Box<Screen>>,
    pub Screen: vt100::Screen,
    pub View: Option<ArmillaryProtocol::PtyView>,
    pub Incomplete: bool,
    pub Editor: Editor,
    pub Revision: u64,
    pub Pending: bool,
    pub Busy: bool,
    pub Stopped: bool,
    pub Fault: String,
    pub Viewport: Rect,
    Due: Instant,
    Acknowledged: u64,
    Observer: Option<tokio::task::AbortHandle>,
}
impl Drop for Panel {
    fn drop(&mut self) {
        if let Some(Observer) = &self.Observer {
            Observer.abort();
        }
    }
}
impl Panel {
    pub fn WaitingForObservation(&self) -> bool {
        match &self.View {
            None => true,
            Some(View) => {
                View.AppliedSequence
                    .parse::<u64>()
                    .expect("Validated sequence")
                    < self.Acknowledged
            }
        }
    }
}

pub(super) enum TerminalReply {
    Observed {
        Epoch: u64,
        Parser: Option<Box<Screen>>,
        Pending: Option<bool>,
    },
    Changed {
        Epoch: u64,
        Revision: Option<u64>,
        Pending: Option<bool>,
    },
}
impl App {
    pub(super) fn OpenTerminal(&mut self, Job: String) -> Result<()> {
        let Session = self.SelectedSession()?;
        self.TerminalEpoch = self.TerminalEpoch.wrapping_add(1);
        let Parser = Box::<Screen>::default();
        self.TerminalJob = Some(Panel {
            FromJob: matches!(self.Dialog, Dialog::Job) && self.TaskId.as_deref() == Some(&Job),
            Session,
            Job,
            Epoch: self.TerminalEpoch,
            Screen: Parser.Screen().clone(),
            Parser: Some(Parser),
            View: None,
            Incomplete: false,
            Editor: Editor::default(),
            Revision: 0,
            Pending: true,
            Busy: false,
            Stopped: false,
            Fault: String::new(),
            Viewport: Rect::default(),
            Due: Instant::now(),
            Acknowledged: 0,
            Observer: None,
        });
        self.Dialog = Dialog::Terminal;
        self.RefreshTerminal();
        Ok(())
    }
    pub(super) fn RefreshTerminal(&mut self) {
        if !matches!(self.Dialog, Dialog::Terminal) {
            return;
        }
        let Some(Panel) = &mut self.TerminalJob else {
            return;
        };
        if Panel.Stopped || Panel.Busy || Panel.Due > Instant::now() {
            return;
        }
        let Some(mut Parser) = Panel.Parser.take() else {
            return;
        };
        let (Session, Job, Scope, Epoch) = (
            Panel.Session.clone(),
            Panel.Job.clone(),
            self.Scope.clone(),
            Panel.Epoch,
        );
        let Initial = Panel.View.is_none();
        let Client = self.Client.clone();
        Panel.Observer = Some(self.Jobs.spawn(async move {
            let Result = Client
                .Request(Command::Job(JobCommand::Observe {
                    Session: Session.clone(),
                    Id: Job.clone(),
                    After: Parser.Cursor(),
                }))
                .await;
            let Parsed = tokio::task::spawn_blocking(move || {
                let Pending = if Initial {
                    Intent::Open(&Scope, &Session, &Job)
                        .and_then(|Journal| Journal.Pending())
                        .map(|P| Some(P.is_some()))
                } else {
                    Ok(None)
                };
                let Result = Result
                    .and_then(|Value| Parser.Accept(&Value, &Session, &Job).map(|()| Value::Null));
                let Known = Pending.as_ref().ok().copied().flatten();
                (Parser, Result.and(Pending.map(|_| Value::Null)), Known)
            })
            .await;
            let (Parser, Result, Pending) = match Parsed {
                Ok((Parser, Result, Pending)) => (Some(Parser), Result, Pending),
                Err(Error) => (
                    None,
                    Err(Failure::New("Connection.Task", Error.to_string())),
                    None,
                ),
            };
            Reply {
                Request: Request::Terminal(TerminalReply::Observed {
                    Epoch,
                    Parser,
                    Pending,
                }),
                Result,
            }
        }));
    }
    fn MutateTerminal(&mut self, Operation: Option<Value>, Clear: bool) -> Result<()> {
        let Panel = self.TerminalJob.as_mut().ok_or_else(model::Identity)?;
        if Panel.Busy {
            return Ok(());
        }
        let Next = if let Some(Operation) = Operation {
            if Panel.Pending {
                return Err(Failure::New(
                    "Submission.Pending",
                    "Retry the original terminal operation",
                ));
            }
            let View = Panel.View.as_ref().ok_or_else(model::Identity)?;
            if Panel.Stopped
                || View
                    .AppliedSequence
                    .parse::<u64>()
                    .map_err(|_| model::Identity())?
                    < Panel.Acknowledged
            {
                return Err(Failure::New(
                    "Job.InteractionConflict",
                    "Refresh the terminal before sending",
                ));
            }
            Some(Intent::Mutation {
                Identity: View.Identity.clone(),
                Request: model::Request(View, Operation)?,
            })
        } else {
            None
        };
        Panel.Busy = true;
        Panel.Fault.clear();
        let Revision = Clear.then_some(Panel.Revision);
        let (Session, Job, Scope, Epoch) = (
            Panel.Session.clone(),
            Panel.Job.clone(),
            self.Scope.clone(),
            Panel.Epoch,
        );
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            let Result =
                Intent::Deliver(Client, Scope.clone(), Session.clone(), Job.clone(), Next).await;
            let Pending = tokio::task::spawn_blocking(move || {
                Intent::Open(&Scope, &Session, &Job)?
                    .Pending()
                    .map(|P| P.is_some())
            })
            .await;
            let Pending = Pending
                .map_err(|Error| Failure::New("Submission.Storage", Error.to_string()))
                .and_then(|P| P);
            let Known = Pending.as_ref().ok().copied();
            let Result = Pending.and(Result);
            Reply {
                Request: Request::Terminal(TerminalReply::Changed {
                    Epoch,
                    Revision,
                    Pending: Known,
                }),
                Result,
            }
        });
        Ok(())
    }
    pub(super) fn TerminalReply(
        &mut self,
        Request: TerminalReply,
        Result: Result<Value>,
    ) -> Result<()> {
        let Epoch = match &Request {
            TerminalReply::Observed { Epoch, .. } | TerminalReply::Changed { Epoch, .. } => *Epoch,
        };
        let Some(Panel) = &mut self.TerminalJob else {
            return Ok(());
        };
        if Panel.Epoch != Epoch
            || !matches!(self.Dialog, Dialog::Terminal)
            || self.Session.as_deref() != Some(&Panel.Session)
        {
            return Ok(());
        }
        match Request {
            TerminalReply::Observed {
                Parser, Pending, ..
            } => {
                Panel.Observer = None;
                if let Some(Parser) = &Parser {
                    Panel.Screen = Parser.Screen().clone();
                    Panel.View = Parser.View.clone();
                    Panel.Incomplete = Parser.Incomplete;
                    Panel.Stopped = Panel
                        .View
                        .as_ref()
                        .is_some_and(|View| View.State != ArmillaryProtocol::PtyState::Running);
                }
                Panel.Parser = Parser;
                if let Some(Pending) = Pending {
                    Panel.Pending = Pending;
                }
                Panel.Due = Instant::now()
                    + Duration::from_millis(ArmillaryProtocol::LimitTerminalPollMilliseconds);
            }
            TerminalReply::Changed {
                Revision, Pending, ..
            } => {
                Panel.Busy = false;
                // A journal read failure is shown below and blocks replacement.
                Panel.Pending = Pending != Some(false);
                if let Ok(Value) = &Result {
                    Panel.Acknowledged = Value["Value"]["AppliedSequence"]
                        .as_str()
                        .and_then(|Sequence| Sequence.parse().ok())
                        .ok_or_else(model::Identity)?;
                    if Revision == Some(Panel.Revision) {
                        Panel.Editor.Replace(String::new());
                        Panel.Revision = Panel.Revision.wrapping_add(1);
                    }
                    Panel.Due = Instant::now();
                }
            }
        }
        if let Err(Error) = Result {
            Panel.Stopped = true;
            Panel.Fault = format!("{} [{}]", self.Locale.Error(&Error, &self.Host), Error.Code);
        }
        Ok(())
    }
    pub(super) fn TerminalPaste(&mut self, Text: &str) -> Result<()> {
        let Panel = self.TerminalJob.as_mut().ok_or_else(model::Identity)?;
        if !Panel.Editor.Insert(Text) {
            return Err(Failure::New("Terminal.Limit", "Paste too large"));
        }
        Panel.Revision = Panel.Revision.wrapping_add(1);
        Ok(())
    }
    pub(super) fn TerminalKey(&mut self, Key: KeyEvent) -> Result<bool> {
        if Key.code == KeyCode::Esc && Key.modifiers.is_empty() {
            self.Dialog = if self.TerminalJob.as_ref().is_some_and(|Panel| Panel.FromJob) {
                Dialog::Job
            } else {
                Dialog::None
            };
            self.TerminalJob = None;
            return Ok(false);
        }
        if matches!(Key.code, KeyCode::F(_)) && !Key.modifiers.is_empty() {
            return Ok(false);
        }
        let Pasted = self.PasteUntil.is_some_and(|Until| Until > Instant::now());
        let Panel = self.TerminalJob.as_mut().ok_or_else(model::Identity)?;
        let Operation = match Key.code {
            KeyCode::F(2) => {
                Panel.Stopped = false;
                Panel.Fault.clear();
                Panel.Due = Instant::now();
                self.RefreshTerminal();
                return Ok(false);
            }
            KeyCode::F(3) if !Pasted => {
                self.MutateTerminal(None, false)?;
                return Ok(false);
            }
            KeyCode::F(4) if !Pasted => Some((
                json!({"Kind":"Resize","Size":{"Rows":u64::from(Panel.Viewport.height).clamp(1, ArmillaryProtocol::LimitPtyDimension),"Columns":u64::from(Panel.Viewport.width).clamp(1, ArmillaryProtocol::LimitPtyDimension)}}),
                false,
            )),
            KeyCode::Char('c') if !Pasted && Key.modifiers == KeyModifiers::CONTROL => {
                Some((model::InputBytes(&[3])?, false))
            }
            KeyCode::F(6) if !Pasted => Some((model::InputBytes(&[4])?, false)),
            KeyCode::F(7) if !Pasted => Some((model::InputBytes(&[27])?, false)),
            KeyCode::F(8) if !Pasted => Some((model::InputBytes(&[9])?, false)),
            KeyCode::F(10) if !Pasted => Some((model::InputBytes(&[13])?, false)),
            KeyCode::Enter if !Pasted && Key.modifiers == KeyModifiers::ALT => {
                Some((model::Input(&Panel.Editor.Buffer.Text, false)?, true))
            }
            _ if !Pasted && self.Keys.Action(Key) == Some(Action::Send) => {
                Some((model::Input(&Panel.Editor.Buffer.Text, true)?, true))
            }
            _ => None,
        };
        if let Some((Operation, Clear)) = Operation {
            self.MutateTerminal(Some(Operation), Clear)?;
            return Ok(false);
        }
        let Panel = self.TerminalJob.as_mut().ok_or_else(model::Identity)?;
        match Key.code {
            KeyCode::Char(Character)
                if !Key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                self.TerminalPaste(&Character.to_string())?;
            }
            _ if self.Keys.Action(Key) == Some(Action::Newline) => {
                self.TerminalPaste("\n")?;
            }
            KeyCode::Left => Panel.Editor.Left(),
            KeyCode::Right => Panel.Editor.Right(),
            KeyCode::Home => Panel.Editor.Home(),
            KeyCode::End => Panel.Editor.End(),
            KeyCode::Up => Panel.Editor.Vertical(false, Panel.Viewport.width as usize),
            KeyCode::Down => Panel.Editor.Vertical(true, Panel.Viewport.width as usize),
            KeyCode::Backspace => {
                Panel.Editor.Backspace();
                Panel.Revision = Panel.Revision.wrapping_add(1);
            }
            KeyCode::Delete => {
                Panel.Editor.Delete();
                Panel.Revision = Panel.Revision.wrapping_add(1);
            }
            _ => {}
        }
        Ok(false)
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[tokio::test]
    async fn TerminalPasteViewportAndStaleRepliesCannotMutateJobsOrConversationDrafts() {
        let Directory = tempfile::tempdir().unwrap();
        let Token = Directory.path().join("token");
        crate::Durable::ReplaceFile(&Token, b"Fixture").unwrap();
        for Language in ["en", "zh-Hans", "la"] {
            let Client = ClientPort::ConnectRemote("http://127.0.0.1:1", &Token)
                .await
                .unwrap();
            let mut App = App::NewIn(
                Client,
                Language,
                "host:actor",
                "Fixture",
                Keys::Load(None).unwrap(),
                Directory.path().join(Language),
                Some("s"),
            )
            .unwrap();
            App.Editor.Insert("conversation 草稿");
            let Before = App.Editor.Buffer.clone();
            App.OpenTerminal("job-a".into()).unwrap();
            let Epoch = App.TerminalEpoch;
            App.TerminalPaste("中文 e\u{301}").unwrap();
            App.Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT))
                .unwrap();
            assert_eq!(
                App.TerminalJob.as_ref().unwrap().Editor.Buffer.Text,
                "中文 e\u{301}\n"
            );
            assert_eq!(App.Jobs.len(), 1);
            for (Width, Height) in [(120, 40), (8, 5), (40, 15)] {
                let mut Terminal =
                    ratatui::Terminal::new(ratatui::backend::TestBackend::new(Width, Height))
                        .unwrap();
                Terminal
                    .draw(|Frame| crate::Terminal::View::Draw(Frame, &mut App))
                    .unwrap();
                assert_eq!(App.Editor.Buffer, Before);
                assert_eq!(App.Jobs.len(), 1);
            }
            App.Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
                .unwrap();
            App.OpenTerminal("job-b".into()).unwrap();
            App.TerminalReply(
                TerminalReply::Changed {
                    Epoch,
                    Revision: Some(0),
                    Pending: Some(false),
                },
                Err(Failure::New("Protocol.Identity", "stale fault")),
            )
            .unwrap();
            let Panel = App.TerminalJob.as_ref().unwrap();
            assert_eq!(Panel.Job, "job-b");
            assert!(Panel.Fault.is_empty());
            assert!(Panel.Pending);
            assert_eq!(App.Editor.Buffer, Before);
        }
    }
}
