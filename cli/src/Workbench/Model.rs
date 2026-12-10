// Adapted from herdr-app `src/model.rs` at commit a547b16 (https://github.com/herdrdev/herdr-app),
// Copyright the herdr authors, licensed under the Apache License, Version 2.0
// (http://www.apache.org/licenses/LICENSE-2.0). Modified for Armillary: spaces, tabs,
// settling, selection and the attention rollup follow herdr-app; a pane shows an
// Armillary view instead of a terminal, the split tree is herdr's `layout.rs`, attention
// comes from Protocol attention items instead of OSC 7501 reports, and closing anything
// closes views only. The register in docs/migration/Herdr代码复用.md lists the changes
// and their tests.
//! The workbench: spaces, each with tabs, each with panes in a split tree, and
//! the view each pane shows. Pure data; the terminal and the page drive it.
use super::Split::{NavDirection, PaneId, TileLayout, findInDirection};
use ArmillaryProtocol::{AttentionItem, AttentionKind, AttentionSubject};
use ratatui::layout::{Direction, Rect};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What a pane shows. Closing a pane closes the view; the work it shows goes on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum View {
    /// A Session's conversation.
    Session { session: String },
    /// One Run of a Session with its approvals.
    Run { session: String, run: String },
    /// One execution of a sub-agent.
    #[serde(rename_all = "camelCase")]
    AgentExecution {
        session: String,
        agent: String,
        execution: String,
    },
    /// A job's output.
    Job { session: String, job: String },
    /// The attention list.
    Attention,
    /// Gateway usage.
    GatewayUsage,
}
impl View {
    /// The Session the view belongs to.
    pub fn session(&self) -> Option<&str> {
        match self {
            Self::Session { session }
            | Self::Run { session, .. }
            | Self::AgentExecution { session, .. }
            | Self::Job { session, .. } => Some(session),
            Self::Attention | Self::GatewayUsage => None,
        }
    }
    /// Whether the view shows an attention item's subject: its own object, or
    /// the conversation of its Session.
    pub fn shows(&self, subject: &AttentionSubject) -> bool {
        let session = subject.sessionId.as_deref();
        match self {
            Self::Session { session: shown } => session == Some(shown.as_str()),
            Self::Run { run, .. } => subject.runId.as_deref() == Some(run.as_str()),
            Self::AgentExecution { execution, .. } => {
                subject.executionId.as_deref() == Some(execution.as_str())
            }
            Self::Job { job, .. } => subject.jobId.as_deref() == Some(job.as_str()),
            Self::Attention | Self::GatewayUsage => false,
        }
    }
    /// The view that shows an item's subject when no pane does: its Run, job or
    /// execution, else its Session's conversation, else the attention list.
    pub fn of(subject: &AttentionSubject) -> Self {
        let Some(session) = subject.sessionId.clone() else {
            return Self::Attention;
        };
        if let Some(job) = &subject.jobId {
            return Self::Job {
                session,
                job: job.clone(),
            };
        }
        if let (Some(agent), Some(execution)) = (&subject.agentId, &subject.executionId) {
            return Self::AgentExecution {
                session,
                agent: agent.clone(),
                execution: execution.clone(),
            };
        }
        match &subject.runId {
            Some(run) => Self::Run {
                session,
                run: run.clone(),
            },
            None => Self::Session { session },
        }
    }
}

/// Herdr's attention priority, from Protocol items: what needs the person,
/// then interruptions and failures, then completions.
pub fn priority(kind: &AttentionKind) -> u8 {
    match kind {
        AttentionKind::Approval | AttentionKind::Decision | AttentionKind::Reconcile => 3,
        AttentionKind::Interrupted | AttentionKind::Failed => 2,
        AttentionKind::Completed => 1,
    }
}
/// Whether an item needs the person.
pub fn needsPerson(kind: &AttentionKind) -> bool {
    priority(kind) == 3
}

/// A named piece of work in a space: its panes and the view in each.
#[derive(Debug)]
pub struct Tab {
    pub id: String,
    pub name: String,
    pub layout: TileLayout,
    pub views: BTreeMap<PaneId, View>,
    /// Put away (ms since the epoch): out of the tab list, still running. Comes
    /// back when it's shown or something in it needs the person.
    pub settled: Option<u64>,
}
impl Tab {
    fn new(id: String, name: String, view: View) -> Self {
        let (layout, pane) = TileLayout::new();
        Self {
            id,
            name,
            layout,
            views: BTreeMap::from([(pane, view)]),
            settled: None,
        }
    }
    pub fn focusedView(&self) -> Option<&View> {
        self.views.get(&self.layout.focused())
    }
    /// The Sessions the tab's panes show.
    pub fn sessions(&self) -> impl Iterator<Item = &str> {
        self.views.values().filter_map(View::session)
    }
}

/// A place to work: its tabs and the selected one.
#[derive(Debug)]
pub struct Space {
    pub id: String,
    pub name: String,
    pub tabs: Vec<Tab>,
    pub active: Option<String>,
}
impl Space {
    pub fn tab(&self, id: &str) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.id == id)
    }
    /// The selected tab, else the first.
    pub fn activeTab(&self) -> Option<&Tab> {
        self.active
            .as_deref()
            .and_then(|active| self.tab(active))
            .or(self.tabs.first())
    }
}

#[derive(Debug)]
pub struct Workbench {
    pub spaces: Vec<Space>,
    /// The selected space.
    pub active: Option<String>,
    /// The number the next new space or tab id takes.
    pub next: u64,
}
impl Default for Workbench {
    fn default() -> Self {
        Self::new(View::Attention)
    }
}
impl Workbench {
    /// One space with one tab showing `view`.
    pub fn new(view: View) -> Self {
        let mut workbench = Self {
            spaces: Vec::new(),
            active: None,
            next: 1,
        };
        workbench.addSpace(view);
        workbench
    }
    fn freshId(&mut self, prefix: &str) -> String {
        let id = format!("{prefix}{}", self.next);
        self.next += 1;
        id
    }
    pub fn activeSpace(&self) -> Option<&Space> {
        self.active
            .as_deref()
            .and_then(|active| self.spaces.iter().find(|space| space.id == active))
            .or(self.spaces.first())
    }
    fn activeSpaceMut(&mut self) -> Option<&mut Space> {
        let id = self.activeSpace()?.id.clone();
        self.spaces.iter_mut().find(|space| space.id == id)
    }
    pub fn activeTab(&self) -> Option<&Tab> {
        self.activeSpace()?.activeTab()
    }
    pub fn activeTabMut(&mut self) -> Option<&mut Tab> {
        let space = self.activeSpaceMut()?;
        let id = space.activeTab()?.id.clone();
        space.tabs.iter_mut().find(|tab| tab.id == id)
    }
    pub fn tabs(&self) -> impl Iterator<Item = &Tab> {
        self.spaces.iter().flat_map(|space| space.tabs.iter())
    }
    fn tabMut(&mut self, id: &str) -> Option<&mut Tab> {
        self.spaces
            .iter_mut()
            .flat_map(|space| space.tabs.iter_mut())
            .find(|tab| tab.id == id)
    }
    /// The view of the focused pane of the selected tab.
    pub fn focusedView(&self) -> Option<&View> {
        self.activeTab()?.focusedView()
    }
    /// Adds a space with one tab showing `view` and selects it.
    pub fn addSpace(&mut self, view: View) -> String {
        let id = self.freshId("s");
        let tabId = self.freshId("t");
        let name = (self.spaces.len() + 1).to_string();
        self.spaces.push(Space {
            id: id.clone(),
            name,
            tabs: vec![Tab::new(tabId.clone(), "1".into(), view)],
            active: Some(tabId),
        });
        self.active = Some(id.clone());
        id
    }
    /// Adds a tab showing `view` to the selected space and selects it.
    pub fn addTab(&mut self, view: View) -> Option<String> {
        let id = self.freshId("t");
        let space = self.activeSpaceMut()?;
        let name = (space.tabs.len() + 1).to_string();
        space.tabs.push(Tab::new(id.clone(), name, view));
        space.active = Some(id.clone());
        Some(id)
    }
    /// Shows `view` in the focused pane.
    pub fn show(&mut self, view: View) {
        if let Some(tab) = self.activeTabMut() {
            let pane = tab.layout.focused();
            tab.views.insert(pane, view);
        }
    }
    /// Focuses a pane showing `view`, the selected tab's first; without one,
    /// the focused pane shows it.
    pub fn reveal(&mut self, view: View) {
        let active = self.activeTab().map(|tab| tab.id.clone());
        let found = self
            .tabs()
            .filter_map(|tab| {
                let pane = tab.views.iter().find(|(_, shown)| **shown == view)?.0;
                Some((tab.id.clone(), *pane))
            })
            .min_by_key(|(tab, _)| Some(tab) != active.as_ref());
        match found {
            Some((tab, pane)) => {
                self.selectTab(&tab);
                if let Some(tab) = self.tabMut(&tab) {
                    tab.layout.focusPane(pane);
                }
            }
            None => self.show(view),
        }
    }
    /// Splits the focused pane and shows `view` in the new pane, which takes focus.
    pub fn split(&mut self, direction: Direction, view: View) -> Option<PaneId> {
        let tab = self.activeTabMut()?;
        let target = tab.layout.focused();
        let pane = tab.layout.splitPane(target, direction, 0.5)?;
        tab.views.insert(pane, view);
        tab.layout.focusPane(pane);
        Some(pane)
    }
    /// Closes the focused pane; the last pane closes its tab, the last tab its
    /// space, and the last space leaves a fresh one showing attention. Only the
    /// view closes: no Session, Run, execution or job is touched.
    pub fn closePane(&mut self) {
        let Some(tab) = self.activeTabMut() else {
            return;
        };
        let pane = tab.layout.focused();
        if tab.layout.closeFocused() {
            tab.views.remove(&pane);
            return;
        }
        let id = tab.id.clone();
        self.closeTab(&id);
    }
    /// Closes a tab and, with its last tab, its space.
    pub fn closeTab(&mut self, id: &str) {
        let Some(index) = self.spaces.iter().position(|space| space.tab(id).is_some()) else {
            return;
        };
        let space = &mut self.spaces[index];
        let position = space
            .tabs
            .iter()
            .position(|tab| tab.id == id)
            .expect("the space holds the tab");
        space.tabs.remove(position);
        if space.active.as_deref() == Some(id) {
            // The tab that slides into the slot, or the last one.
            space.active = space
                .tabs
                .get(position)
                .or(space.tabs.last())
                .map(|tab| tab.id.clone());
        }
        if space.tabs.is_empty() {
            let spaceId = space.id.clone();
            self.closeSpace(&spaceId);
        }
    }
    /// Closes a space. Without spaces left, a fresh one shows attention.
    pub fn closeSpace(&mut self, id: &str) {
        let Some(index) = self.spaces.iter().position(|space| space.id == id) else {
            return;
        };
        let wasActive = self.activeSpace().is_some_and(|space| space.id == id);
        self.spaces.remove(index);
        if self.spaces.is_empty() {
            self.addSpace(View::Attention);
        } else if wasActive {
            self.active = self
                .spaces
                .get(index)
                .or(self.spaces.last())
                .map(|space| space.id.clone());
        }
    }
    /// Moves focus to the nearest pane in a direction within the selected tab.
    pub fn focusToward(&mut self, nav: NavDirection, area: Rect) {
        let Some(tab) = self.activeTabMut() else {
            return;
        };
        let panes = tab.layout.panes(area);
        let Some(focused) = panes.iter().find(|pane| pane.isFocused) else {
            return;
        };
        if let Some(target) = findInDirection(focused, nav, &panes) {
            tab.layout.focusPane(target);
        }
    }
    /// The tabs of the selected space the tab list shows: the ones not put away.
    pub fn listedTabs(&self) -> Vec<&Tab> {
        match self.activeSpace() {
            Some(space) => space
                .tabs
                .iter()
                .filter(|tab| tab.settled.is_none())
                .collect(),
            None => Vec::new(),
        }
    }
    /// Selects the listed tab `offset` places from the selected one.
    pub fn cycleTab(&mut self, offset: isize) {
        let listed: Vec<String> = self.listedTabs().iter().map(|tab| tab.id.clone()).collect();
        let Some(current) = self.activeTab().map(|tab| tab.id.clone()) else {
            return;
        };
        let Some(position) = listed.iter().position(|id| *id == current) else {
            if let Some(first) = listed.first() {
                self.selectTab(&first.clone());
            }
            return;
        };
        let count = listed.len() as isize;
        let next = (position as isize + offset).rem_euclid(count) as usize;
        self.selectTab(&listed[next]);
    }
    /// Selects the space `offset` places from the selected one.
    pub fn cycleSpace(&mut self, offset: isize) {
        let Some(current) = self.activeSpace().map(|space| space.id.clone()) else {
            return;
        };
        let position = self
            .spaces
            .iter()
            .position(|space| space.id == current)
            .expect("the selected space exists");
        let count = self.spaces.len() as isize;
        let next = (position as isize + offset).rem_euclid(count) as usize;
        self.active = Some(self.spaces[next].id.clone());
    }
    /// Selects a tab and its space. Shown again, a settled tab is back.
    pub fn selectTab(&mut self, id: &str) -> bool {
        let Some(space) = self.spaces.iter_mut().find(|space| space.tab(id).is_some()) else {
            return false;
        };
        space.active = Some(id.into());
        self.active = Some(space.id.clone());
        self.unsettle(id);
        true
    }
    /// Puts a tab away. The shown one hands over to the next listed tab of its
    /// space, if there is one.
    pub fn settle(&mut self, id: &str, now: u64) -> bool {
        let Some(tab) = self.tabMut(id) else {
            return false;
        };
        tab.settled = Some(now);
        let Some(space) = self.spaces.iter_mut().find(|space| space.tab(id).is_some()) else {
            return true;
        };
        if space.activeTab().is_some_and(|tab| tab.id == id) {
            let position = space
                .tabs
                .iter()
                .position(|tab| tab.id == id)
                .expect("the space holds the tab");
            let count = space.tabs.len();
            if let Some(next) = (1..count)
                .map(|offset| &space.tabs[(position + offset) % count])
                .find(|tab| tab.settled.is_none())
            {
                space.active = Some(next.id.clone());
            }
        }
        true
    }
    pub fn unsettle(&mut self, id: &str) -> bool {
        self.tabMut(id)
            .is_some_and(|tab| tab.settled.take().is_some())
    }
    /// The pane showing an item's subject: its space, tab and pane.
    pub fn locate(&self, subject: &AttentionSubject) -> Option<(String, String, PaneId)> {
        // A pane of the object itself beats one of its Session's conversation.
        let mut best: Option<(String, String, PaneId, bool)> = None;
        for space in &self.spaces {
            for tab in &space.tabs {
                for (pane, view) in &tab.views {
                    if !view.shows(subject) {
                        continue;
                    }
                    let exact = !matches!(view, View::Session { .. });
                    if best.as_ref().is_none_or(|found| exact && !found.3) {
                        best = Some((space.id.clone(), tab.id.clone(), *pane, exact));
                    }
                }
            }
        }
        best.map(|(space, tab, pane, _)| (space, tab, pane))
    }
    /// Jumps to the pane showing an item's subject; without one, a new pane
    /// of the selected tab shows it.
    pub fn jump(&mut self, subject: &AttentionSubject) {
        if let Some((_, tab, pane)) = self.locate(subject) {
            self.selectTab(&tab);
            if let Some(tab) = self.tabMut(&tab) {
                tab.layout.focusPane(pane);
            }
            return;
        }
        self.split(Direction::Horizontal, View::of(subject));
    }
    /// The most urgent kind among the items of the Sessions a tab shows.
    pub fn rollup(tab: &Tab, items: &[AttentionItem]) -> Option<AttentionKind> {
        let sessions: Vec<&str> = tab.sessions().collect();
        items
            .iter()
            .filter(|item| {
                item.subject
                    .sessionId
                    .as_deref()
                    .is_some_and(|session| sessions.contains(&session))
            })
            .map(|item| item.kind.clone())
            .max_by_key(priority)
    }
    /// Brings back every settled tab that shows a Session with an item that
    /// needs the person. Returns whether any came back.
    pub fn recall(&mut self, items: &[AttentionItem]) -> bool {
        let urgent: Vec<&str> = items
            .iter()
            .filter(|item| needsPerson(&item.kind))
            .filter_map(|item| item.subject.sessionId.as_deref())
            .collect();
        let mut recalled = false;
        for tab in self
            .spaces
            .iter_mut()
            .flat_map(|space| space.tabs.iter_mut())
        {
            if tab.settled.is_some() && tab.sessions().any(|session| urgent.contains(&session)) {
                tab.settled = None;
                recalled = true;
            }
        }
        recalled
    }
}
