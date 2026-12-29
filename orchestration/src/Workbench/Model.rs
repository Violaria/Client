// Adapted from herdr-app `src/model.rs` at commit a547b16 (https://github.com/herdrdev/herdr-app),
// Copyright the herdr authors, licensed under the Apache License, Version 2.0
// (http://www.apache.org/licenses/LICENSE-2.0). Modified for Armillary: spaces, tabs,
// settling, selection and the attention rollup follow herdr-app; a space belongs to a
// workspace of the Host, a pane shows an Armillary view instead of a terminal, the split
// tree is herdr's `layout.rs`, attention comes from Protocol attention items instead of
// OSC 7501 reports, and closing anything closes views only. The register in docs/migration/Herdr代码复用.md lists the changes
// and their tests.
//! The workbench: spaces, each with tabs, each with panes in a split tree, and
//! the view each pane shows. Pure data; the terminal and the page drive it.
use super::Split::{Direction, Rect};
use super::Split::{FindInDirection, NavDirection, PaneId, TileLayout};
use ArmillaryProtocol::{AttentionItem, AttentionKind, AttentionSubject};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What a pane shows. Closing a pane closes the view; the work it shows goes on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "Kind")]
pub enum View {
    /// A Session's conversation.
    Session { Session: String },
    /// One Run of a Session with its approvals.
    Run { Session: String, Run: String },
    /// One execution of a sub-agent.
    AgentExecution {
        Session: String,
        Agent: String,
        Execution: String,
    },
    /// A job's output.
    Job { Session: String, Job: String },
    /// The lobby: the sky clock and how to open a Session.
    Lobby,
    /// Gateway usage.
    GatewayUsage,
    /// The Host overview: its readings, devices, Sessions, instances and usage.
    Host,
}
impl View {
    /// The Session the view belongs to.
    pub fn BoundSession(&self) -> Option<&str> {
        match self {
            Self::Session { Session }
            | Self::Run { Session, .. }
            | Self::AgentExecution { Session, .. }
            | Self::Job { Session, .. } => Some(Session),
            Self::Lobby | Self::GatewayUsage | Self::Host => None,
        }
    }
    /// Whether the view shows an attention item's subject: its own object, or
    /// the conversation of its Session.
    pub fn Shows(&self, Subject: &AttentionSubject) -> bool {
        let Session = Subject.SessionId.as_deref();
        match self {
            Self::Session { Session: Shown } => Session == Some(Shown.as_str()),
            Self::Run { Run, .. } => Subject.RunId.as_deref() == Some(Run.as_str()),
            Self::AgentExecution { Execution, .. } => {
                Subject.ExecutionId.as_deref() == Some(Execution.as_str())
            }
            Self::Job { Job, .. } => Subject.JobId.as_deref() == Some(Job.as_str()),
            Self::Lobby | Self::GatewayUsage | Self::Host => false,
        }
    }
    /// The view that shows an item's subject when no pane does: its Run, job or
    /// execution, else its Session's conversation, else the lobby.
    pub fn Of(Subject: &AttentionSubject) -> Self {
        let Some(Session) = Subject.SessionId.clone() else {
            return Self::Lobby;
        };
        if let Some(Job) = &Subject.JobId {
            return Self::Job {
                Session,
                Job: Job.clone(),
            };
        }
        if let (Some(Agent), Some(Execution)) = (&Subject.AgentId, &Subject.ExecutionId) {
            return Self::AgentExecution {
                Session,
                Agent: Agent.clone(),
                Execution: Execution.clone(),
            };
        }
        match &Subject.RunId {
            Some(Run) => Self::Run {
                Session,
                Run: Run.clone(),
            },
            None => Self::Session { Session },
        }
    }
}

pub use crate::Notification::{NeedsPerson, Priority};

/// A named piece of work in a space: its panes and the view in each.
#[derive(Debug)]
pub struct Tab {
    pub Id: String,
    pub Name: String,
    pub Layout: TileLayout,
    pub Views: BTreeMap<PaneId, View>,
    /// Put away (ms since the epoch): out of the tab list, still running. Comes
    /// back when it's shown or something in it needs the person.
    pub Settled: Option<u64>,
}
impl Tab {
    fn New(Id: String, Name: String, View: View) -> Self {
        let (Layout, Pane) = TileLayout::New();
        Self {
            Id,
            Name,
            Layout,
            Views: BTreeMap::from([(Pane, View)]),
            Settled: None,
        }
    }
    pub fn FocusedView(&self) -> Option<&View> {
        self.Views.get(&self.Layout.Focused())
    }
    /// The Sessions the tab's panes show.
    pub fn Sessions(&self) -> impl Iterator<Item = &str> {
        self.Views.values().filter_map(View::BoundSession)
    }
}

/// A place to work: the workspace it belongs to, its tabs and the selected one.
#[derive(Debug)]
pub struct Space {
    pub Id: String,
    pub Name: String,
    /// The Host's workspace. Only a fresh workbench's first space has none,
    /// until a Session opens in it.
    pub Workspace: Option<String>,
    pub Tabs: Vec<Tab>,
    pub Active: Option<String>,
}
impl Space {
    pub fn Tab(&self, Id: &str) -> Option<&Tab> {
        self.Tabs.iter().find(|Tab| Tab.Id == Id)
    }
    /// The selected tab, else the first.
    pub fn ActiveTab(&self) -> Option<&Tab> {
        self.Active
            .as_deref()
            .and_then(|Active| self.Tab(Active))
            .or(self.Tabs.first())
    }
}

/// How the sidebar is drawn, as the person chose: expanded or collapsed and
/// its width. Without a choice the terminal's width decides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SidebarLayout {
    pub Expanded: Option<bool>,
    pub Width: Option<u16>,
}

#[derive(Debug)]
pub struct Workbench {
    pub Spaces: Vec<Space>,
    /// The selected space.
    pub Active: Option<String>,
    /// The number the next new space or tab id takes.
    pub Next: u64,
    pub Sidebar: SidebarLayout,
}
impl Default for Workbench {
    fn default() -> Self {
        Self::New(View::Lobby)
    }
}
impl Workbench {
    /// One space of no workspace with one tab showing `view`.
    pub fn New(View: View) -> Self {
        let mut Workbench = Self {
            Spaces: Vec::new(),
            Active: None,
            Next: 1,
            Sidebar: SidebarLayout::default(),
        };
        Workbench.AddSpace(None, View);
        Workbench
    }
    fn FreshId(&mut self, Prefix: &str) -> String {
        let Id = format!("{Prefix}{}", self.Next);
        self.Next += 1;
        Id
    }
    pub fn ActiveSpace(&self) -> Option<&Space> {
        self.Active
            .as_deref()
            .and_then(|Active| self.Spaces.iter().find(|Space| Space.Id == Active))
            .or(self.Spaces.first())
    }
    fn ActiveSpaceMut(&mut self) -> Option<&mut Space> {
        let Id = self.ActiveSpace()?.Id.clone();
        self.Spaces.iter_mut().find(|Space| Space.Id == Id)
    }
    pub fn ActiveTab(&self) -> Option<&Tab> {
        self.ActiveSpace()?.ActiveTab()
    }
    pub fn ActiveTabMut(&mut self) -> Option<&mut Tab> {
        let Space = self.ActiveSpaceMut()?;
        let Id = Space.ActiveTab()?.Id.clone();
        Space.Tabs.iter_mut().find(|Tab| Tab.Id == Id)
    }
    pub fn Tabs(&self) -> impl Iterator<Item = &Tab> {
        self.Spaces.iter().flat_map(|Space| Space.Tabs.iter())
    }
    fn TabMut(&mut self, Id: &str) -> Option<&mut Tab> {
        self.Spaces
            .iter_mut()
            .flat_map(|Space| Space.Tabs.iter_mut())
            .find(|Tab| Tab.Id == Id)
    }
    /// The view of the focused pane of the selected tab.
    pub fn FocusedView(&self) -> Option<&View> {
        self.ActiveTab()?.FocusedView()
    }
    /// Adds a space of a workspace with one tab showing `view` and selects it.
    pub fn AddSpace(&mut self, Workspace: Option<String>, View: View) -> String {
        let Id = self.FreshId("s");
        let TabId = self.FreshId("t");
        // A space of no workspace is named by its place.
        let Name = match &Workspace {
            Some(Workspace) => Workspace.clone(),
            None => (self.Spaces.len() + 1).to_string(),
        };
        self.Spaces.push(Space {
            Id: Id.clone(),
            Name,
            Workspace,
            Tabs: vec![Tab::New(TabId.clone(), "1".into(), View)],
            Active: Some(TabId),
        });
        self.Active = Some(Id.clone());
        Id
    }
    /// The space of a workspace.
    pub fn SpaceOf(&self, Workspace: &str) -> Option<&Space> {
        self.Spaces
            .iter()
            .find(|Space| Space.Workspace.as_deref() == Some(Workspace))
    }
    /// Selects the space of a workspace. Without one, the selected space takes the
    /// workspace when it belongs to none and shows only the lobby; otherwise a new
    /// space shows the lobby.
    pub fn SelectWorkspace(&mut self, Workspace: &str) {
        if let Some(Id) = self.SpaceOf(Workspace).map(|Space| Space.Id.clone()) {
            self.Active = Some(Id);
            return;
        }
        if let Some(Space) = self.ActiveSpaceMut()
            && Space.Workspace.is_none()
            && Space
                .Tabs
                .iter()
                .all(|Tab| Tab.Views.values().all(|Shown| *Shown == View::Lobby))
        {
            Space.Workspace = Some(Workspace.into());
            Space.Name = Workspace.into();
            return;
        }
        self.AddSpace(Some(Workspace.into()), View::Lobby);
    }
    /// The selected space takes a workspace when it belongs to none and no
    /// other space belongs to the workspace.
    pub fn Bind(&mut self, Workspace: &str) {
        if self.SpaceOf(Workspace).is_some() {
            return;
        }
        if let Some(Space) = self.ActiveSpaceMut()
            && Space.Workspace.is_none()
        {
            Space.Workspace = Some(Workspace.into());
            Space.Name = Workspace.into();
        }
    }
    /// Shows a view of a workspace: focuses a pane already showing it, else
    /// shows it in the focused pane of the workspace's space.
    pub fn Open(&mut self, Workspace: &str, View: View) {
        if self
            .Tabs()
            .any(|Tab| Tab.Views.values().any(|Shown| *Shown == View))
        {
            self.Reveal(View);
            self.Bind(Workspace);
            return;
        }
        self.SelectWorkspace(Workspace);
        self.Show(View);
    }
    /// Adds a tab showing `view` to the selected space and selects it.
    pub fn AddTab(&mut self, View: View) -> Option<String> {
        let Id = self.FreshId("t");
        let Space = self.ActiveSpaceMut()?;
        let Name = (Space.Tabs.len() + 1).to_string();
        Space.Tabs.push(Tab::New(Id.clone(), Name, View));
        Space.Active = Some(Id.clone());
        Some(Id)
    }
    /// Shows `view` in the focused pane.
    pub fn Show(&mut self, View: View) {
        if let Some(Tab) = self.ActiveTabMut() {
            let Pane = Tab.Layout.Focused();
            Tab.Views.insert(Pane, View);
        }
    }
    /// Focuses a pane showing `view`, the selected tab's first; without one,
    /// the focused pane shows it.
    pub fn Reveal(&mut self, View: View) {
        let Active = self.ActiveTab().map(|Tab| Tab.Id.clone());
        let Found = self
            .Tabs()
            .filter_map(|Tab| {
                let Pane = Tab.Views.iter().find(|(_, Shown)| **Shown == View)?.0;
                Some((Tab.Id.clone(), *Pane))
            })
            .min_by_key(|(Tab, _)| Some(Tab) != Active.as_ref());
        match Found {
            Some((Tab, Pane)) => {
                self.SelectTab(&Tab);
                if let Some(Tab) = self.TabMut(&Tab) {
                    Tab.Layout.FocusPane(Pane);
                }
            }
            None => self.Show(View),
        }
    }
    /// Splits the focused pane and shows `view` in the new pane, which takes focus.
    pub fn Split(&mut self, Direction: Direction, View: View) -> Option<PaneId> {
        let Tab = self.ActiveTabMut()?;
        let Target = Tab.Layout.Focused();
        let Pane = Tab.Layout.SplitPane(Target, Direction, 0.5)?;
        Tab.Views.insert(Pane, View);
        Tab.Layout.FocusPane(Pane);
        Some(Pane)
    }
    /// Closes the focused pane; the last pane closes its tab, the last tab its
    /// space, and the last space leaves a fresh one showing the lobby. Only the
    /// view closes: no Session, Run, execution or job is touched.
    pub fn ClosePane(&mut self) {
        let Some(Tab) = self.ActiveTabMut() else {
            return;
        };
        let Pane = Tab.Layout.Focused();
        if Tab.Layout.CloseFocused() {
            Tab.Views.remove(&Pane);
            return;
        }
        let Id = Tab.Id.clone();
        self.CloseTab(&Id);
    }
    /// Closes a tab and, with its last tab, its space.
    pub fn CloseTab(&mut self, Id: &str) {
        let Some(Index) = self.Spaces.iter().position(|Space| Space.Tab(Id).is_some()) else {
            return;
        };
        let Space = &mut self.Spaces[Index];
        let Position = Space
            .Tabs
            .iter()
            .position(|Tab| Tab.Id == Id)
            .expect("the space holds the tab");
        Space.Tabs.remove(Position);
        if Space.Active.as_deref() == Some(Id) {
            // The tab that slides into the slot, or the last one.
            Space.Active = Space
                .Tabs
                .get(Position)
                .or(Space.Tabs.last())
                .map(|Tab| Tab.Id.clone());
        }
        if Space.Tabs.is_empty() {
            let SpaceId = Space.Id.clone();
            self.CloseSpace(&SpaceId);
        }
    }
    /// Closes a space; its workspace stays on the Host. Without spaces left, a
    /// fresh one shows the lobby.
    pub fn CloseSpace(&mut self, Id: &str) {
        let Some(Index) = self.Spaces.iter().position(|Space| Space.Id == Id) else {
            return;
        };
        let WasActive = self.ActiveSpace().is_some_and(|Space| Space.Id == Id);
        self.Spaces.remove(Index);
        if self.Spaces.is_empty() {
            self.AddSpace(None, View::Lobby);
        } else if WasActive {
            self.Active = self
                .Spaces
                .get(Index)
                .or(self.Spaces.last())
                .map(|Space| Space.Id.clone());
        }
    }
    /// Moves focus to the nearest pane in a direction within the selected tab.
    pub fn FocusToward(&mut self, Nav: NavDirection, Area: Rect) {
        let Some(Tab) = self.ActiveTabMut() else {
            return;
        };
        let Panes = Tab.Layout.Panes(Area);
        let Some(Focused) = Panes.iter().find(|Pane| Pane.IsFocused) else {
            return;
        };
        if let Some(Target) = FindInDirection(Focused, Nav, &Panes) {
            Tab.Layout.FocusPane(Target);
        }
    }
    /// The tabs of the selected space the tab list shows: the ones not put away.
    pub fn ListedTabs(&self) -> Vec<&Tab> {
        match self.ActiveSpace() {
            Some(Space) => Space
                .Tabs
                .iter()
                .filter(|Tab| Tab.Settled.is_none())
                .collect(),
            None => Vec::new(),
        }
    }
    /// Selects the listed tab `offset` places from the selected one.
    pub fn CycleTab(&mut self, Offset: isize) {
        let Listed: Vec<String> = self.ListedTabs().iter().map(|Tab| Tab.Id.clone()).collect();
        let Some(Current) = self.ActiveTab().map(|Tab| Tab.Id.clone()) else {
            return;
        };
        let Some(Position) = Listed.iter().position(|Id| *Id == Current) else {
            if let Some(First) = Listed.first() {
                self.SelectTab(&First.clone());
            }
            return;
        };
        let Count = Listed.len() as isize;
        let Next = (Position as isize + Offset).rem_euclid(Count) as usize;
        self.SelectTab(&Listed[Next]);
    }
    /// Selects the space `offset` places from the selected one.
    pub fn CycleSpace(&mut self, Offset: isize) {
        let Some(Current) = self.ActiveSpace().map(|Space| Space.Id.clone()) else {
            return;
        };
        let Position = self
            .Spaces
            .iter()
            .position(|Space| Space.Id == Current)
            .expect("the selected space exists");
        let Count = self.Spaces.len() as isize;
        let Next = (Position as isize + Offset).rem_euclid(Count) as usize;
        self.Active = Some(self.Spaces[Next].Id.clone());
    }
    /// Selects a tab and its space. Shown again, a settled tab is back.
    pub fn SelectTab(&mut self, Id: &str) -> bool {
        let Some(Space) = self.Spaces.iter_mut().find(|Space| Space.Tab(Id).is_some()) else {
            return false;
        };
        Space.Active = Some(Id.into());
        self.Active = Some(Space.Id.clone());
        self.Unsettle(Id);
        true
    }
    /// Puts a tab away. The shown one hands over to the next listed tab of its
    /// space, if there is one.
    pub fn Settle(&mut self, Id: &str, Now: u64) -> bool {
        let Some(Tab) = self.TabMut(Id) else {
            return false;
        };
        Tab.Settled = Some(Now);
        let Some(Space) = self.Spaces.iter_mut().find(|Space| Space.Tab(Id).is_some()) else {
            return true;
        };
        if Space.ActiveTab().is_some_and(|Tab| Tab.Id == Id) {
            let Position = Space
                .Tabs
                .iter()
                .position(|Tab| Tab.Id == Id)
                .expect("the space holds the tab");
            let Count = Space.Tabs.len();
            if let Some(Next) = (1..Count)
                .map(|Offset| &Space.Tabs[(Position + Offset) % Count])
                .find(|Tab| Tab.Settled.is_none())
            {
                Space.Active = Some(Next.Id.clone());
            }
        }
        true
    }
    pub fn Unsettle(&mut self, Id: &str) -> bool {
        self.TabMut(Id)
            .is_some_and(|Tab| Tab.Settled.take().is_some())
    }
    /// The pane showing an item's subject: its space, tab and pane.
    pub fn Locate(&self, Subject: &AttentionSubject) -> Option<(String, String, PaneId)> {
        // A pane of the object itself beats one of its Session's conversation.
        let mut Best: Option<(String, String, PaneId, bool)> = None;
        for Space in &self.Spaces {
            for Tab in &Space.Tabs {
                for (Pane, View) in &Tab.Views {
                    if !View.Shows(Subject) {
                        continue;
                    }
                    let Exact = !matches!(View, View::Session { .. });
                    if Best.as_ref().is_none_or(|Found| Exact && !Found.3) {
                        Best = Some((Space.Id.clone(), Tab.Id.clone(), *Pane, Exact));
                    }
                }
            }
        }
        Best.map(|(Space, Tab, Pane, _)| (Space, Tab, Pane))
    }
    /// Jumps to the pane showing an item's subject; without one, a new pane
    /// of the selected tab shows it.
    pub fn Jump(&mut self, Subject: &AttentionSubject) {
        if let Some((_, Tab, Pane)) = self.Locate(Subject) {
            self.SelectTab(&Tab);
            if let Some(Tab) = self.TabMut(&Tab) {
                Tab.Layout.FocusPane(Pane);
            }
            return;
        }
        self.Split(Direction::Horizontal, View::Of(Subject));
    }
    /// The most urgent kind among the items of the Sessions a tab shows.
    pub fn Rollup(Tab: &Tab, Items: &[AttentionItem]) -> Option<AttentionKind> {
        let Sessions: Vec<&str> = Tab.Sessions().collect();
        Items
            .iter()
            .filter(|Item| {
                Item.Subject
                    .SessionId
                    .as_deref()
                    .is_some_and(|Session| Sessions.contains(&Session))
            })
            .map(|Item| Item.Kind.clone())
            .max_by_key(Priority)
    }
    /// Brings back every settled tab that shows a Session with an item that
    /// needs the person. Returns whether any came back.
    pub fn Recall(&mut self, Items: &[AttentionItem]) -> bool {
        let Urgent: Vec<&str> = Items
            .iter()
            .filter(|Item| NeedsPerson(&Item.Kind))
            .filter_map(|Item| Item.Subject.SessionId.as_deref())
            .collect();
        let mut Recalled = false;
        for Tab in self
            .Spaces
            .iter_mut()
            .flat_map(|Space| Space.Tabs.iter_mut())
        {
            if Tab.Settled.is_some() && Tab.Sessions().any(|Session| Urgent.contains(&Session)) {
                Tab.Settled = None;
                Recalled = true;
            }
        }
        Recalled
    }
}
