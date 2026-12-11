//! The terminal workbench: the Sessions its panes show, each followed live,
//! the attention list and stream, notices, prefix keys and the saved layout.
use super::*;
use crate::{
    Ports::{ClientApiCommand, GatewayCommand},
    Registry::GatewayOperation,
    Workbench::{
        Model::Priority, Notification::Decide, Split::NavDirection, Store, View, Workbench,
    },
};
use ArmillaryProtocol::{AttentionEvent, AttentionItem, AttentionKind, AttentionList};
use ratatui::layout::Direction;
use std::collections::BTreeSet;

/// One Session a pane shows: its projection once the snapshot arrived, and
/// the task that observes it.
pub(super) struct Follower {
    pub Projection: Option<SessionProjection>,
    /// Updates of an older observer of the same Session carry another number.
    Generation: u64,
    Task: Option<JoinHandle<()>>,
    /// Set when its observation ended with a fault.
    pub Stopped: bool,
}
impl Drop for Follower {
    fn drop(&mut self) {
        if let Some(Task) = &self.Task {
            Task.abort();
        }
    }
}
/// An update observed for a Session by the observer of a generation.
pub(super) type Observed = (String, u64, Result<Update>);
/// How long the attention stream waits before reading the list again after it ended.
const AttentionRetry: Duration = Duration::from_secs(2);
/// The usage a gateway usage pane shows: the last day.
const UsageWindowMs: u64 = 24 * 60 * 60 * 1000;

fn NowMs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("System clock after 1970")
        .as_millis() as u64
}
/// Orders items as the sidebar lists them: what needs the person first, newest first within a kind.
fn Order<Item: std::borrow::Borrow<AttentionItem>>(Items: &mut [Item]) {
    Items.sort_by(|Left, Right| {
        let (Left, Right): (&AttentionItem, &AttentionItem) = (Left.borrow(), Right.borrow());
        Priority(&Right.Kind)
            .cmp(&Priority(&Left.Kind))
            .then_with(|| {
                let Sequence = |Item: &AttentionItem| Item.Sequence.parse::<u64>().ok();
                Sequence(Right).cmp(&Sequence(Left))
            })
    });
}
/// The Sessions whose titles one tick asks for.
const Titles: usize = 4;
/// What a Session is about: the oldest message of a person on a history page.
pub(super) fn TitleOf(Page: &Value) -> Option<String> {
    let Items = Page["Items"].as_array()?;
    let Preview = Items
        .iter()
        .rfind(|Item| Item["Role"] == "User")?
        .get("Preview")?
        .as_str()?;
    let Title = Preview.split_whitespace().collect::<Vec<_>>().join(" ");
    (!Title.is_empty()).then_some(Title)
}
impl App {
    /// What the sidebar lists: one item for each Session, the one that needs
    /// the person or else the latest, and the items of no Session.
    pub(in crate::Terminal) fn Activity(&self) -> Vec<&AttentionItem> {
        let Sequence = |Item: &AttentionItem| Item.Sequence.parse::<u64>().ok();
        let mut Shown: Vec<&AttentionItem> = Vec::new();
        for Item in &self.Attention {
            let Known = Item.Subject.SessionId.as_ref().and_then(|Session| {
                Shown
                    .iter()
                    .position(|Other| Other.Subject.SessionId.as_ref() == Some(Session))
            });
            match Known {
                None => Shown.push(Item),
                // Items that need the person come first in the list.
                Some(At) if crate::Workbench::Model::NeedsPerson(&Shown[At].Kind) => {}
                Some(At) if Sequence(Item) > Sequence(Shown[At]) => Shown[At] = Item,
                Some(_) => {}
            }
        }
        Order(&mut Shown);
        Shown
    }
    /// Asks what the listed Sessions are about, a few at a time.
    fn AskTitles(&mut self) {
        let Missing: Vec<String> = self
            .Activity()
            .into_iter()
            .filter_map(|Item| Item.Subject.SessionId.clone())
            .filter(|Session| !self.TitlesAsked.contains(Session))
            .take(Titles)
            .collect();
        for Session in Missing {
            self.TitlesAsked.insert(Session.clone());
            self.Spawn(
                Request::Title(Session.clone()),
                Command::Session(SessionCommand::History {
                    Session,
                    Before: None,
                    Text: None,
                }),
            );
        }
    }
    /// Where the layout of a scope is kept, beside the drafts.
    pub(super) fn LayoutPath(Directory: &std::path::Path, Scope: &str) -> PathBuf {
        use sha2::{Digest, Sha256};
        Directory
            .join("workbench")
            .join(format!("{:x}.json", Sha256::digest(Scope)))
    }
    /// Every open window owns its layout for its lifetime, including after it leaves the lobby.
    pub(super) fn WindowLayout(
        Directory: &std::path::Path,
        Scope: &str,
    ) -> Result<(PathBuf, std::fs::File)> {
        let Primary = Self::LayoutPath(Directory, Scope);
        std::fs::create_dir_all(Primary.parent().expect("Layout parent")).map_err(IoError)?;
        for Index in 0_u64.. {
            let Path = if Index == 0 {
                Primary.clone()
            } else {
                Primary.with_extension(format!("{Index}.json"))
            };
            let Lease = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(Path.with_extension("lock"))
                .map_err(IoError)?;
            match Lease.try_lock() {
                Ok(()) => return Ok((Path, Lease)),
                Err(std::fs::TryLockError::WouldBlock) => continue,
                Err(std::fs::TryLockError::Error(Error)) => return Err(IoError(Error)),
            }
        }
        unreachable!()
    }
    /// The saved workbench, or a fresh one with the fault that made the saved one unusable.
    pub(super) fn OpenWorkbench(Path: &std::path::Path) -> (Workbench, Option<Failure>) {
        match Store::Load(Path) {
            Ok(Some(Workbench)) => (Workbench, None),
            Ok(None) => (Workbench::default(), None),
            Err(Fault) => (Workbench::default(), Some(Fault)),
        }
    }
    /// The Session a dot names in a text command: the one shown, else the one
    /// selected last on this Host.
    pub(in crate::Terminal) fn DotSession(&self) -> Result<String> {
        self.Session
            .clone()
            .or_else(|| self.LastSession.clone())
            .ok_or_else(|| Failure::New("Argument.Session", "Select a Session"))
    }
    /// The Session the focused pane shows.
    pub fn Viewing(&self) -> Option<&str> {
        self.Workbench.FocusedView().and_then(View::BoundSession)
    }
    pub fn Snapshot(&self) -> Option<&Value> {
        self.Projection(self.Session.as_deref()?)
            .map(|Projection| Projection.State.Snapshot())
    }
    /// Lines of the selected Session's transcript as last drawn.
    pub fn TranscriptLength(&self) -> usize {
        self.Session
            .as_deref()
            .and_then(|Session| self.Projection(Session))
            .map_or(0, |Projection| Projection.Transcript.Len())
    }
    pub fn Projection(&self, Session: &str) -> Option<&SessionProjection> {
        self.Followers.get(Session)?.Projection.as_ref()
    }
    pub fn ProjectionMut(&mut self, Session: &str) -> Option<&mut SessionProjection> {
        self.Followers.get_mut(Session)?.Projection.as_mut()
    }
    /// Whether the observation of a followed Session ended with a fault.
    pub fn Stopped(&self, Session: &str) -> bool {
        self.Followers
            .get(Session)
            .is_some_and(|Follower| Follower.Stopped)
    }
    /// Marks every transcript for rebuilding, as after a change of language or tools.
    pub(in crate::Terminal) fn Invalidate(&mut self) {
        for Follower in self.Followers.values_mut() {
            if let Some(Projection) = &mut Follower.Projection {
                Projection.Invalidate();
            }
        }
    }
    /// Takes in a snapshot and observes its Session from its cursor.
    pub(crate) fn Admit(&mut self, Snapshot: Value, Session: &str) -> Result<()> {
        let (Projection, Cursor) = SessionProjection::New(Snapshot, Session)?;
        self.Generation += 1;
        let Generation = self.Generation;
        let mut Observer = Observer::New(self.Client.clone(), Session, Cursor);
        let Sender = self.UpdateSender.clone();
        let Id = Session.to_owned();
        let Task = tokio::spawn(async move {
            loop {
                let Next = Observer.Next().await;
                let Failed = Next.is_err();
                if Sender.send((Id.clone(), Generation, Next)).await.is_err() || Failed {
                    break;
                }
            }
        });
        self.Followers.insert(
            Session.into(),
            Follower {
                Projection: Some(Projection),
                Generation,
                Task: Some(Task),
                Stopped: false,
            },
        );
        Ok(())
    }
    /// Applies an update to the Session it was observed for, unless a newer
    /// observer replaced the one that saw it.
    pub(super) fn Observed(&mut self, (Session, Generation, Update): Observed) {
        let Focused = self.Session.as_deref() == Some(Session.as_str());
        let Some(Follower) = self.Followers.get_mut(&Session) else {
            return;
        };
        if Follower.Generation != Generation {
            return;
        }
        let Some(Projection) = Follower.Projection.as_mut() else {
            return;
        };
        let Applied = Update.and_then(|Update| {
            let Event = matches!(Update, Update::Event(_));
            Projection
                .Apply(Update, &self.Locale, &self.Tools)
                .map(|Notice| (Event, Notice))
        });
        match Applied {
            Ok((Event, Notice)) => {
                if !Focused {
                    return;
                }
                if let Some(Notice) = Notice {
                    self.Notice = Notice;
                } else if Event && self.Notice == self.Locale.T(M::Reconnect) {
                    self.Notice.clear();
                }
            }
            Err(Error) => {
                Follower.Task = None;
                Follower.Stopped = true;
                if Focused {
                    self.Report(Error);
                    self.Notice = format!(
                        "{} {}",
                        self.Notice,
                        self.Locale.T(M::TuiObservationStopped)
                    );
                }
            }
        }
    }
    /// The Sessions the panes of the selected tab show, and the selected Session.
    fn ShownSessions(&self) -> BTreeSet<String> {
        let mut Shown: BTreeSet<String> = self
            .Workbench
            .ActiveTab()
            .into_iter()
            .flat_map(|Tab| Tab.Sessions())
            .map(String::from)
            .collect();
        Shown.extend(self.Session.clone());
        Shown
    }
    /// Follows each Session a pane shows and stops following the rest.
    fn Follow(&mut self) {
        let Shown = self.ShownSessions();
        self.Followers.retain(|Session, _| Shown.contains(Session));
        for Session in Shown {
            if self.Followers.contains_key(&Session) {
                continue;
            }
            self.Generation += 1;
            let Generation = self.Generation;
            self.Followers.insert(
                Session.clone(),
                Follower {
                    Projection: None,
                    Generation,
                    Task: None,
                    Stopped: false,
                },
            );
            self.Spawn(
                Request::Follow(Session.clone(), Generation),
                Command::Session(SessionCommand::Snapshot(Session)),
            );
        }
    }
    /// The snapshot of a Session a pane shows arrived.
    pub(super) fn Followed(&mut self, Session: &str, Generation: u64, Value: Value) -> Result<()> {
        if self
            .Followers
            .get(Session)
            .is_some_and(|Follower| Follower.Generation == Generation)
        {
            self.Admit(Value, Session)?;
        }
        Ok(())
    }
    /// Brings the selected Session, the followed Sessions and the saved
    /// layout in line with the workbench after it changed.
    pub(in crate::Terminal) fn WorkbenchChanged(&mut self) -> Result<()> {
        self.LayoutChanged = true;
        if let Some(Session) = self.Viewing().map(String::from)
            && self.Session.as_deref() != Some(Session.as_str())
        {
            if self.Projection(&Session).is_some() {
                return self.Select(&Session, None);
            }
            self.ChooseSession(Session);
        }
        self.Follow();
        self.SeeViewed();
        Ok(())
    }
    pub(in crate::Terminal) fn SaveLayout(&mut self) -> Result<()> {
        if !self.LayoutChanged {
            return Ok(());
        }
        self.LayoutChanged = false;
        Store::Save(&self.LayoutPath, &self.Workbench)
    }

    /// Reads the attention list from its first page.
    pub(super) fn ListAttention(&mut self, After: Option<String>) {
        if After.is_none() {
            self.AttentionStream = None;
            self.AttentionRetry = None;
        }
        self.Spawn(
            Request::Attention(After.clone()),
            Command::ClientApi(Box::new(ClientApiCommand::Attention { After })),
        );
    }
    pub(super) fn AttentionListed(&mut self, After: Option<String>, Value: Value) -> Result<()> {
        let List: AttentionList = serde_json::from_value(Value)
            .map_err(|Error| Failure::New("Protocol.Invalid", Error.to_string()))?;
        if After.is_none() {
            self.Attention.clear();
            self.AttentionCursor = Some(
                List.Cursor
                    .parse()
                    .map_err(|_| Failure::New("Protocol.Invalid", "Invalid attention cursor"))?,
            );
        }
        for Item in List.Items {
            self.Attention.retain(|Known| Known.Id != Item.Id);
            self.Attention.push(Item);
        }
        Order(&mut self.Attention);
        if let Some(Next) = List.Next {
            self.ListAttention(Some(Next));
            return Ok(());
        }
        // The stream replays from the first page's cursor, so what changed
        // while later pages were read arrives as events.
        let Cursor = self.AttentionCursor.expect("First page read");
        let Client = self.Client.clone();
        let Sender = self.AttentionSender.clone();
        self.AttentionStream = Some(AbortOnDrop(tokio::spawn(async move {
            let mut Events: Option<crate::Ports::AttentionEvents> = None;
            loop {
                let Next = match &mut Events {
                    Some(Events) => Events.Next().await,
                    None => match Client.AttentionEvents(Cursor).await {
                        Ok(Opened) => {
                            Events = Some(Opened);
                            continue;
                        }
                        Err(Error) => Err(Error),
                    },
                };
                let Ended = !matches!(Next, Ok(Some(_)));
                if Sender.send(Next).await.is_err() || Ended {
                    return;
                }
            }
        })));
        if self.Workbench.Recall(&self.Attention) {
            self.LayoutChanged = true;
        }
        self.SeeViewed();
        Ok(())
    }
    /// One attention event, the end of the stream, or its fault.
    pub(super) fn AttentionEvent(&mut self, Next: Result<Option<AttentionEvent>>) {
        let Event = match Next {
            Ok(Some(Event)) => Event,
            Ok(None) => {
                self.AttentionStream = None;
                self.AttentionRetry = Some(Instant::now() + AttentionRetry);
                return;
            }
            Err(Error) => {
                self.AttentionStream = None;
                self.AttentionRetry = Some(Instant::now() + AttentionRetry);
                // A cursor older than the retained events reads the list again at once.
                if Error.Code != "Events.ResetRequired" {
                    self.Report(Error);
                }
                return;
            }
        };
        let Now = Instant::now();
        match (&Event.Item, Event.Kind.as_str()) {
            (Some(Item), "Attention.Upserted") => {
                self.Attention.retain(|Known| Known.Id != Item.Id);
                self.Attention.push(Item.clone());
                Order(&mut self.Attention);
            }
            _ => {
                self.Attention.retain(|Known| Known.Id != Event.ItemId);
                self.Notices.Retire(&Event.ItemId, Now);
            }
        }
        let Decision = Decide(&Event, self.Viewing());
        if Decision.Notify
            && let Some(Item) = Event.Item.clone()
        {
            self.Notices.Push(Item, Now);
        }
        if let (Some(Cursor), Some(Session)) = (
            Decision.MarkSeen,
            Event
                .Item
                .as_ref()
                .and_then(|Item| Item.Subject.SessionId.clone()),
        ) {
            self.MarkSeen(Session, Cursor);
        }
        if self.Workbench.Recall(&self.Attention) {
            self.LayoutChanged = true;
        }
        self.SidebarClamp();
    }
    fn MarkSeen(&mut self, Session: String, Cursor: String) {
        self.Spawn(
            Request::Seen,
            Command::ClientApi(Box::new(ClientApiCommand::MarkSeen { Session, Cursor })),
        );
    }
    /// Marks the outcomes of the viewed Session seen: the person sees them.
    fn SeeViewed(&mut self) {
        let Some(Session) = self.Viewing().map(String::from) else {
            return;
        };
        let Cursor = self
            .Attention
            .iter()
            .filter(|Item| Item.Subject.SessionId.as_deref() == Some(Session.as_str()))
            .filter(|Item| matches!(Item.Kind, AttentionKind::Completed | AttentionKind::Failed))
            .filter_map(|Item| Item.SessionSequence.as_deref()?.parse::<u64>().ok())
            .max();
        if let Some(Cursor) = Cursor {
            self.MarkSeen(Session, Cursor.to_string());
        }
    }
    fn SidebarClamp(&mut self) {
        let Listed = self.Activity().len();
        if let Some(Selected) = &mut self.Sidebar {
            *Selected = (*Selected).min(Listed.saturating_sub(1));
        }
    }
    /// Each tick: notices that ran their time, the attention stream to
    /// reopen, and the usage a pane shows.
    pub(super) fn WorkbenchTick(&mut self) {
        let Now = Instant::now();
        self.Notices.Tick(Now);
        self.AskTitles();
        if self.AttentionRetry.is_some_and(|At| At <= Now) {
            self.ListAttention(None);
        }
        let UsageShown = self
            .Workbench
            .ActiveTab()
            .is_some_and(|Tab| Tab.Views.values().any(|View| *View == View::GatewayUsage));
        if UsageShown && !self.UsageBusy && self.Tick.is_multiple_of(50) {
            self.UsageBusy = true;
            let Until = NowMs();
            self.Spawn(
                Request::Usage,
                Command::Gateway(GatewayCommand {
                    Operation: GatewayOperation::UsageQuery,
                    Input: json!({"FromUnixMs":Until.saturating_sub(UsageWindowMs),"UntilUnixMs":Until,"Limit":50}),
                }),
            );
        }
    }

    /// A key after the workbench prefix. Returns whether it was one of the workbench's.
    pub(super) fn WorkbenchKey(&mut self, Key: KeyEvent) -> Result<bool> {
        let Area = self.PaneArea;
        let Workbench = &mut self.Workbench;
        match Key.code {
            KeyCode::F(1) => {
                self.Dialog = Dialog::Help;
                self.DialogScroll = 0;
                return Ok(true);
            }
            KeyCode::Char('%' | '|') => {
                Workbench.Split(Direction::Horizontal, View::Attention);
            }
            KeyCode::Char('"' | '-') => {
                Workbench.Split(Direction::Vertical, View::Attention);
            }
            KeyCode::Left | KeyCode::Char('h') => Workbench.FocusToward(NavDirection::Left, Area),
            KeyCode::Right | KeyCode::Char('l') => Workbench.FocusToward(NavDirection::Right, Area),
            KeyCode::Up | KeyCode::Char('k') => Workbench.FocusToward(NavDirection::Up, Area),
            KeyCode::Down | KeyCode::Char('j') => Workbench.FocusToward(NavDirection::Down, Area),
            KeyCode::Char(Resize @ ('H' | 'J' | 'K' | 'L')) => {
                let Nav = match Resize {
                    'H' => NavDirection::Left,
                    'J' => NavDirection::Down,
                    'K' => NavDirection::Up,
                    _ => NavDirection::Right,
                };
                if let Some(Tab) = Workbench.ActiveTabMut() {
                    Tab.Layout.ResizeFocused(Nav, 0.05, Area);
                }
            }
            KeyCode::Char('x') => Workbench.ClosePane(),
            KeyCode::Char('c') => {
                Workbench.AddTab(View::Attention);
            }
            KeyCode::Char('&') => {
                if let Some(Id) = Workbench.ActiveTab().map(|Tab| Tab.Id.clone()) {
                    Workbench.CloseTab(&Id);
                }
            }
            KeyCode::Char('n') => Workbench.CycleTab(1),
            KeyCode::Char('p') => Workbench.CycleTab(-1),
            KeyCode::Char('C') => {
                Workbench.AddSpace(View::Attention);
            }
            KeyCode::Char('X') => {
                if let Some(Id) = Workbench.ActiveSpace().map(|Space| Space.Id.clone()) {
                    Workbench.CloseSpace(&Id);
                }
            }
            KeyCode::Char('N') => Workbench.CycleSpace(1),
            KeyCode::Char('P') => Workbench.CycleSpace(-1),
            KeyCode::Char('z') => {
                if let Some(Id) = Workbench.ActiveTab().map(|Tab| Tab.Id.clone()) {
                    Workbench.Settle(&Id, NowMs());
                }
            }
            KeyCode::Char('Z') => {
                // The tab settled last comes back first.
                if let Some(Id) = Workbench
                    .Tabs()
                    .filter(|Tab| Tab.Settled.is_some())
                    .max_by_key(|Tab| Tab.Settled)
                    .map(|Tab| Tab.Id.clone())
                {
                    Workbench.SelectTab(&Id);
                }
            }
            KeyCode::Char(Digit @ '1'..='9') => {
                let Index = Digit as usize - '1' as usize;
                if let Some(Id) = Workbench.ListedTabs().get(Index).map(|Tab| Tab.Id.clone()) {
                    Workbench.SelectTab(&Id);
                }
            }
            KeyCode::Char('t') => Workbench.Show(View::Attention),
            KeyCode::Char('g') => Workbench.Show(View::GatewayUsage),
            KeyCode::Char('s') => {
                if let Some(Session) = self.Session.clone() {
                    self.Workbench.Show(View::Session { Session });
                }
            }
            KeyCode::Char('a') => {
                self.Sidebar = match self.Sidebar {
                    Some(_) => None,
                    None => Some(0),
                };
                self.SidebarClamp();
                return Ok(true);
            }
            _ => return Ok(false),
        }
        self.WorkbenchChanged()?;
        Ok(true)
    }
    /// A key while the attention sidebar holds the selection.
    pub(super) fn SidebarKey(&mut self, Code: KeyCode) -> Result<()> {
        let Some(Selected) = self.Sidebar else {
            return Ok(());
        };
        match Code {
            KeyCode::Up => self.Sidebar = Some(Selected.saturating_sub(1)),
            KeyCode::Down => {
                self.Sidebar = Some((Selected + 1).min(self.Activity().len().saturating_sub(1)))
            }
            KeyCode::Enter => {
                if let Some(Item) = self.Activity().get(Selected) {
                    let Subject = Item.Subject.clone();
                    self.Workbench.Jump(&Subject);
                    self.Sidebar = None;
                    self.WorkbenchChanged()?;
                }
            }
            _ => self.Sidebar = None,
        }
        Ok(())
    }
    /// A mouse press: focuses the pane under it.
    pub(super) fn Click(&mut self, Column: u16, Row: u16) -> Result<()> {
        let Some(Tab) = self.Workbench.ActiveTabMut() else {
            return Ok(());
        };
        let Some(Pane) = Tab
            .Layout
            .Panes(self.PaneArea)
            .into_iter()
            .find(|Pane| Pane.Rect.contains((Column, Row).into()))
        else {
            return Ok(());
        };
        if Pane.Id != Tab.Layout.Focused() {
            Tab.Layout.FocusPane(Pane.Id);
            self.WorkbenchChanged()?;
        }
        Ok(())
    }
}
/// A task that ends when its handle is dropped.
pub(super) struct AbortOnDrop(pub JoinHandle<()>);
impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}
