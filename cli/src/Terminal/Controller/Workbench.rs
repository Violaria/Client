//! The terminal workbench: the Sessions its panes show, each followed live,
//! the attention list and stream, notices, prefix keys and the saved layout.
use super::*;
use crate::{
    Ports::{ClientApiCommand, GatewayCommand},
    Registry::GatewayOperation,
    Workbench::{
        View, Workbench, Model::priority, Notification::decide, Split::NavDirection, Store,
    },
};
use ArmillaryProtocol::{AttentionEvent, AttentionItem, AttentionKind, AttentionList};
use ratatui::layout::Direction;
use std::collections::BTreeSet;

/// One Session a pane shows: its projection once the snapshot arrived, and
/// the task that observes it.
pub(super) struct Follower {
    pub projection: Option<SessionProjection>,
    /// Updates of an older observer of the same Session carry another number.
    generation: u64,
    task: Option<JoinHandle<()>>,
    /// Set when its observation ended with a fault.
    pub stopped: bool,
}
impl Drop for Follower {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}
/// An update observed for a Session by the observer of a generation.
pub(super) type Observed = (String, u64, Result<Update>);
/// How long the attention stream waits before reading the list again after it ended.
const ATTENTION_RETRY: Duration = Duration::from_secs(2);
/// The usage a gateway usage pane shows: the last day.
const USAGE_WINDOW_MS: u64 = 24 * 60 * 60 * 1000;

fn nowMs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("System clock after 1970")
        .as_millis() as u64
}
/// Orders items as the sidebar lists them: what needs the person first, newest first within a kind.
fn order<Item: std::borrow::Borrow<AttentionItem>>(items: &mut [Item]) {
    items.sort_by(|left, right| {
        let (left, right): (&AttentionItem, &AttentionItem) = (left.borrow(), right.borrow());
        priority(&right.kind)
            .cmp(&priority(&left.kind))
            .then_with(|| {
                let sequence = |item: &AttentionItem| item.sequence.parse::<u64>().ok();
                sequence(right).cmp(&sequence(left))
            })
    });
}
/// The Sessions whose titles one tick asks for.
const TITLES: usize = 4;
/// What a Session is about: the oldest message of a person on a history page.
pub(super) fn titleOf(page: &Value) -> Option<String> {
    let items = page["items"].as_array()?;
    let preview = items
        .iter()
        .rfind(|item| item["role"] == "user")?
        .get("preview")?
        .as_str()?;
    let title = preview.split_whitespace().collect::<Vec<_>>().join(" ");
    (!title.is_empty()).then_some(title)
}
impl App {
    /// What the sidebar lists: one item for each Session, the one that needs
    /// the person or else the latest, and the items of no Session.
    pub(in crate::Terminal) fn activity(&self) -> Vec<&AttentionItem> {
        let sequence = |item: &AttentionItem| item.sequence.parse::<u64>().ok();
        let mut shown: Vec<&AttentionItem> = Vec::new();
        for item in &self.attention {
            let known = item.subject.sessionId.as_ref().and_then(|session| {
                shown
                    .iter()
                    .position(|other| other.subject.sessionId.as_ref() == Some(session))
            });
            match known {
                None => shown.push(item),
                // Items that need the person come first in the list.
                Some(at) if crate::Workbench::Model::needsPerson(&shown[at].kind) => {}
                Some(at) if sequence(item) > sequence(shown[at]) => shown[at] = item,
                Some(_) => {}
            }
        }
        order(&mut shown);
        shown
    }
    /// Asks what the listed Sessions are about, a few at a time.
    fn askTitles(&mut self) {
        let missing: Vec<String> = self
            .activity()
            .into_iter()
            .filter_map(|item| item.subject.sessionId.clone())
            .filter(|session| !self.titlesAsked.contains(session))
            .take(TITLES)
            .collect();
        for session in missing {
            self.titlesAsked.insert(session.clone());
            self.spawn(
                Request::Title(session.clone()),
                Command::Session(SessionCommand::History {
                    session,
                    before: None,
                    text: None,
                }),
            );
        }
    }
    /// Where the layout of a scope is kept, beside the drafts.
    pub(super) fn layoutPath(directory: &std::path::Path, scope: &str) -> PathBuf {
        use sha2::{Digest, Sha256};
        directory
            .join("workbench")
            .join(format!("{:x}.json", Sha256::digest(scope)))
    }
    /// Every open window owns its layout for its lifetime, including after it leaves the lobby.
    pub(super) fn windowLayout(
        directory: &std::path::Path,
        scope: &str,
    ) -> Result<(PathBuf, std::fs::File)> {
        let primary = Self::layoutPath(directory, scope);
        std::fs::create_dir_all(primary.parent().expect("Layout parent")).map_err(ioError)?;
        for index in 0_u64.. {
            let path = if index == 0 {
                primary.clone()
            } else {
                primary.with_extension(format!("{index}.json"))
            };
            let lease = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(path.with_extension("lock"))
                .map_err(ioError)?;
            match lease.try_lock() {
                Ok(()) => return Ok((path, lease)),
                Err(std::fs::TryLockError::WouldBlock) => continue,
                Err(std::fs::TryLockError::Error(error)) => return Err(ioError(error)),
            }
        }
        unreachable!()
    }
    /// The saved workbench, or a fresh one with the fault that made the saved one unusable.
    pub(super) fn openWorkbench(path: &std::path::Path) -> (Workbench, Option<Failure>) {
        match Store::load(path) {
            Ok(Some(workbench)) => (workbench, None),
            Ok(None) => (Workbench::default(), None),
            Err(fault) => (Workbench::default(), Some(fault)),
        }
    }
    /// The Session a dot names in a text command: the one shown, else the one
    /// selected last on this Host.
    pub(in crate::Terminal) fn dotSession(&self) -> Result<String> {
        self.session
            .clone()
            .or_else(|| self.lastSession.clone())
            .ok_or_else(|| Failure::new("argument.session", "Select a Session"))
    }
    /// The Session the focused pane shows.
    pub fn viewing(&self) -> Option<&str> {
        self.workbench.focusedView().and_then(View::session)
    }
    pub fn snapshot(&self) -> Option<&Value> {
        self.projection(self.session.as_deref()?)
            .map(|projection| projection.State.Snapshot())
    }
    /// Lines of the selected Session's transcript as last drawn.
    pub fn transcriptLength(&self) -> usize {
        self.session
            .as_deref()
            .and_then(|session| self.projection(session))
            .map_or(0, |projection| projection.transcript.len())
    }
    pub fn projection(&self, session: &str) -> Option<&SessionProjection> {
        self.followers.get(session)?.projection.as_ref()
    }
    pub fn projectionMut(&mut self, session: &str) -> Option<&mut SessionProjection> {
        self.followers.get_mut(session)?.projection.as_mut()
    }
    /// Whether the observation of a followed Session ended with a fault.
    pub fn stopped(&self, session: &str) -> bool {
        self.followers
            .get(session)
            .is_some_and(|follower| follower.stopped)
    }
    /// Marks every transcript for rebuilding, as after a change of language or tools.
    pub(in crate::Terminal) fn invalidate(&mut self) {
        for follower in self.followers.values_mut() {
            if let Some(projection) = &mut follower.projection {
                projection.invalidate();
            }
        }
    }
    /// Takes in a snapshot and observes its Session from its cursor.
    pub(crate) fn admit(&mut self, snapshot: Value, session: &str) -> Result<()> {
        let (projection, cursor) = SessionProjection::new(snapshot, session)?;
        self.generation += 1;
        let generation = self.generation;
        let mut observer = Observer::new(self.client.clone(), session, cursor);
        let sender = self.updateSender.clone();
        let id = session.to_owned();
        let task = tokio::spawn(async move {
            loop {
                let next = observer.next().await;
                let failed = next.is_err();
                if sender.send((id.clone(), generation, next)).await.is_err() || failed {
                    break;
                }
            }
        });
        self.followers.insert(
            session.into(),
            Follower {
                projection: Some(projection),
                generation,
                task: Some(task),
                stopped: false,
            },
        );
        Ok(())
    }
    /// Applies an update to the Session it was observed for, unless a newer
    /// observer replaced the one that saw it.
    pub(super) fn observed(&mut self, (session, generation, update): Observed) {
        let focused = self.session.as_deref() == Some(session.as_str());
        let Some(follower) = self.followers.get_mut(&session) else {
            return;
        };
        if follower.generation != generation {
            return;
        }
        let Some(projection) = follower.projection.as_mut() else {
            return;
        };
        let applied = update.and_then(|update| {
            let event = matches!(update, Update::Event(_));
            projection
                .apply(update, &self.locale, &self.tools)
                .map(|notice| (event, notice))
        });
        match applied {
            Ok((event, notice)) => {
                if !focused {
                    return;
                }
                if let Some(notice) = notice {
                    self.notice = notice;
                } else if event && self.notice == self.locale.t(M::Reconnect) {
                    self.notice.clear();
                }
            }
            Err(error) => {
                follower.task = None;
                follower.stopped = true;
                if focused {
                    self.report(error);
                    self.notice = format!(
                        "{} {}",
                        self.notice,
                        self.locale.t(M::TuiObservationStopped)
                    );
                }
            }
        }
    }
    /// The Sessions the panes of the selected tab show, and the selected Session.
    fn shownSessions(&self) -> BTreeSet<String> {
        let mut shown: BTreeSet<String> = self
            .workbench
            .activeTab()
            .into_iter()
            .flat_map(|tab| tab.sessions())
            .map(String::from)
            .collect();
        shown.extend(self.session.clone());
        shown
    }
    /// Follows each Session a pane shows and stops following the rest.
    fn follow(&mut self) {
        let shown = self.shownSessions();
        self.followers.retain(|session, _| shown.contains(session));
        for session in shown {
            if self.followers.contains_key(&session) {
                continue;
            }
            self.generation += 1;
            let generation = self.generation;
            self.followers.insert(
                session.clone(),
                Follower {
                    projection: None,
                    generation,
                    task: None,
                    stopped: false,
                },
            );
            self.spawn(
                Request::Follow(session.clone(), generation),
                Command::Session(SessionCommand::Snapshot(session)),
            );
        }
    }
    /// The snapshot of a Session a pane shows arrived.
    pub(super) fn followed(&mut self, session: &str, generation: u64, value: Value) -> Result<()> {
        if self
            .followers
            .get(session)
            .is_some_and(|follower| follower.generation == generation)
        {
            self.admit(value, session)?;
        }
        Ok(())
    }
    /// Brings the selected Session, the followed Sessions and the saved
    /// layout in line with the workbench after it changed.
    pub(in crate::Terminal) fn workbenchChanged(&mut self) -> Result<()> {
        self.layoutChanged = true;
        if let Some(session) = self.viewing().map(String::from)
            && self.session.as_deref() != Some(session.as_str())
        {
            if self.projection(&session).is_some() {
                return self.select(&session, None);
            }
            self.chooseSession(session);
        }
        self.follow();
        self.seeViewed();
        Ok(())
    }
    pub(in crate::Terminal) fn saveLayout(&mut self) -> Result<()> {
        if !self.layoutChanged {
            return Ok(());
        }
        self.layoutChanged = false;
        Store::save(&self.layoutPath, &self.workbench)
    }

    /// Reads the attention list from its first page.
    pub(super) fn listAttention(&mut self, after: Option<String>) {
        if after.is_none() {
            self.attentionStream = None;
            self.attentionRetry = None;
        }
        self.spawn(
            Request::Attention(after.clone()),
            Command::ClientApi(Box::new(ClientApiCommand::Attention { after })),
        );
    }
    pub(super) fn attentionListed(&mut self, after: Option<String>, value: Value) -> Result<()> {
        let list: AttentionList = serde_json::from_value(value)
            .map_err(|error| Failure::new("protocol.invalid", error.to_string()))?;
        if after.is_none() {
            self.attention.clear();
            self.attentionCursor = Some(
                list.cursor
                    .parse()
                    .map_err(|_| Failure::new("protocol.invalid", "Invalid attention cursor"))?,
            );
        }
        for item in list.items {
            self.attention.retain(|known| known.id != item.id);
            self.attention.push(item);
        }
        order(&mut self.attention);
        if let Some(next) = list.next {
            self.listAttention(Some(next));
            return Ok(());
        }
        // The stream replays from the first page's cursor, so what changed
        // while later pages were read arrives as events.
        let cursor = self.attentionCursor.expect("First page read");
        let client = self.client.clone();
        let sender = self.attentionSender.clone();
        self.attentionStream = Some(AbortOnDrop(tokio::spawn(async move {
            let mut events: Option<crate::Ports::AttentionEvents> = None;
            loop {
                let next = match &mut events {
                    Some(events) => events.next().await,
                    None => match client.attentionEvents(cursor).await {
                        Ok(opened) => {
                            events = Some(opened);
                            continue;
                        }
                        Err(error) => Err(error),
                    },
                };
                let ended = !matches!(next, Ok(Some(_)));
                if sender.send(next).await.is_err() || ended {
                    return;
                }
            }
        })));
        if self.workbench.recall(&self.attention) {
            self.layoutChanged = true;
        }
        self.seeViewed();
        Ok(())
    }
    /// One attention event, the end of the stream, or its fault.
    pub(super) fn attentionEvent(&mut self, next: Result<Option<AttentionEvent>>) {
        let event = match next {
            Ok(Some(event)) => event,
            Ok(None) => {
                self.attentionStream = None;
                self.attentionRetry = Some(Instant::now() + ATTENTION_RETRY);
                return;
            }
            Err(error) => {
                self.attentionStream = None;
                self.attentionRetry = Some(Instant::now() + ATTENTION_RETRY);
                // A cursor older than the retained events reads the list again at once.
                if error.code != "events.resetRequired" {
                    self.report(error);
                }
                return;
            }
        };
        let now = Instant::now();
        match (&event.item, event.kind.as_str()) {
            (Some(item), "attention.upserted") => {
                self.attention.retain(|known| known.id != item.id);
                self.attention.push(item.clone());
                order(&mut self.attention);
            }
            _ => {
                self.attention.retain(|known| known.id != event.itemId);
                self.notices.retire(&event.itemId, now);
            }
        }
        let decision = decide(&event, self.viewing());
        if decision.notify
            && let Some(item) = event.item.clone()
        {
            self.notices.push(item, now);
        }
        if let (Some(cursor), Some(session)) = (
            decision.markSeen,
            event
                .item
                .as_ref()
                .and_then(|item| item.subject.sessionId.clone()),
        ) {
            self.markSeen(session, cursor);
        }
        if self.workbench.recall(&self.attention) {
            self.layoutChanged = true;
        }
        self.sidebarClamp();
    }
    fn markSeen(&mut self, session: String, cursor: String) {
        self.spawn(
            Request::Seen,
            Command::ClientApi(Box::new(ClientApiCommand::MarkSeen { session, cursor })),
        );
    }
    /// Marks the outcomes of the viewed Session seen: the person sees them.
    fn seeViewed(&mut self) {
        let Some(session) = self.viewing().map(String::from) else {
            return;
        };
        let cursor = self
            .attention
            .iter()
            .filter(|item| item.subject.sessionId.as_deref() == Some(session.as_str()))
            .filter(|item| matches!(item.kind, AttentionKind::Completed | AttentionKind::Failed))
            .filter_map(|item| item.sessionSequence.as_deref()?.parse::<u64>().ok())
            .max();
        if let Some(cursor) = cursor {
            self.markSeen(session, cursor.to_string());
        }
    }
    fn sidebarClamp(&mut self) {
        let listed = self.activity().len();
        if let Some(selected) = &mut self.sidebar {
            *selected = (*selected).min(listed.saturating_sub(1));
        }
    }
    /// Each tick: notices that ran their time, the attention stream to
    /// reopen, and the usage a pane shows.
    pub(super) fn workbenchTick(&mut self) {
        let now = Instant::now();
        self.notices.tick(now);
        self.askTitles();
        if self.attentionRetry.is_some_and(|at| at <= now) {
            self.listAttention(None);
        }
        let usageShown = self
            .workbench
            .activeTab()
            .is_some_and(|tab| tab.views.values().any(|view| *view == View::GatewayUsage));
        if usageShown && !self.usageBusy && self.tick.is_multiple_of(50) {
            self.usageBusy = true;
            let until = nowMs();
            self.spawn(
                Request::Usage,
                Command::Gateway(GatewayCommand {
                    operation: GatewayOperation::UsageQuery,
                    input: json!({"fromUnixMs":until.saturating_sub(USAGE_WINDOW_MS),"untilUnixMs":until,"limit":50}),
                }),
            );
        }
    }

    /// A key after the workbench prefix. Returns whether it was one of the workbench's.
    pub(super) fn workbenchKey(&mut self, key: KeyEvent) -> Result<bool> {
        let area = self.paneArea;
        let workbench = &mut self.workbench;
        match key.code {
            KeyCode::F(1) => {
                self.dialog = Dialog::Help;
                self.dialogScroll = 0;
                return Ok(true);
            }
            KeyCode::Char('%' | '|') => {
                workbench.split(Direction::Horizontal, View::Attention);
            }
            KeyCode::Char('"' | '-') => {
                workbench.split(Direction::Vertical, View::Attention);
            }
            KeyCode::Left | KeyCode::Char('h') => workbench.focusToward(NavDirection::Left, area),
            KeyCode::Right | KeyCode::Char('l') => workbench.focusToward(NavDirection::Right, area),
            KeyCode::Up | KeyCode::Char('k') => workbench.focusToward(NavDirection::Up, area),
            KeyCode::Down | KeyCode::Char('j') => workbench.focusToward(NavDirection::Down, area),
            KeyCode::Char(resize @ ('H' | 'J' | 'K' | 'L')) => {
                let nav = match resize {
                    'H' => NavDirection::Left,
                    'J' => NavDirection::Down,
                    'K' => NavDirection::Up,
                    _ => NavDirection::Right,
                };
                if let Some(tab) = workbench.activeTabMut() {
                    tab.layout.resizeFocused(nav, 0.05, area);
                }
            }
            KeyCode::Char('x') => workbench.closePane(),
            KeyCode::Char('c') => {
                workbench.addTab(View::Attention);
            }
            KeyCode::Char('&') => {
                if let Some(id) = workbench.activeTab().map(|tab| tab.id.clone()) {
                    workbench.closeTab(&id);
                }
            }
            KeyCode::Char('n') => workbench.cycleTab(1),
            KeyCode::Char('p') => workbench.cycleTab(-1),
            KeyCode::Char('C') => {
                workbench.addSpace(View::Attention);
            }
            KeyCode::Char('X') => {
                if let Some(id) = workbench.activeSpace().map(|space| space.id.clone()) {
                    workbench.closeSpace(&id);
                }
            }
            KeyCode::Char('N') => workbench.cycleSpace(1),
            KeyCode::Char('P') => workbench.cycleSpace(-1),
            KeyCode::Char('z') => {
                if let Some(id) = workbench.activeTab().map(|tab| tab.id.clone()) {
                    workbench.settle(&id, nowMs());
                }
            }
            KeyCode::Char('Z') => {
                // The tab settled last comes back first.
                if let Some(id) = workbench
                    .tabs()
                    .filter(|tab| tab.settled.is_some())
                    .max_by_key(|tab| tab.settled)
                    .map(|tab| tab.id.clone())
                {
                    workbench.selectTab(&id);
                }
            }
            KeyCode::Char(digit @ '1'..='9') => {
                let index = digit as usize - '1' as usize;
                if let Some(id) = workbench.listedTabs().get(index).map(|tab| tab.id.clone()) {
                    workbench.selectTab(&id);
                }
            }
            KeyCode::Char('t') => workbench.show(View::Attention),
            KeyCode::Char('g') => workbench.show(View::GatewayUsage),
            KeyCode::Char('s') => {
                if let Some(session) = self.session.clone() {
                    self.workbench.show(View::Session { session });
                }
            }
            KeyCode::Char('a') => {
                self.sidebar = match self.sidebar {
                    Some(_) => None,
                    None => Some(0),
                };
                self.sidebarClamp();
                return Ok(true);
            }
            _ => return Ok(false),
        }
        self.workbenchChanged()?;
        Ok(true)
    }
    /// A key while the attention sidebar holds the selection.
    pub(super) fn sidebarKey(&mut self, code: KeyCode) -> Result<()> {
        let Some(selected) = self.sidebar else {
            return Ok(());
        };
        match code {
            KeyCode::Up => self.sidebar = Some(selected.saturating_sub(1)),
            KeyCode::Down => {
                self.sidebar = Some((selected + 1).min(self.activity().len().saturating_sub(1)))
            }
            KeyCode::Enter => {
                if let Some(item) = self.activity().get(selected) {
                    let subject = item.subject.clone();
                    self.workbench.jump(&subject);
                    self.sidebar = None;
                    self.workbenchChanged()?;
                }
            }
            _ => self.sidebar = None,
        }
        Ok(())
    }
    /// A mouse press: focuses the pane under it.
    pub(super) fn click(&mut self, column: u16, row: u16) -> Result<()> {
        let Some(tab) = self.workbench.activeTabMut() else {
            return Ok(());
        };
        let Some(pane) = tab
            .layout
            .panes(self.paneArea)
            .into_iter()
            .find(|pane| pane.rect.contains((column, row).into()))
        else {
            return Ok(());
        };
        if pane.id != tab.layout.focused() {
            tab.layout.focusPane(pane.id);
            self.workbenchChanged()?;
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
