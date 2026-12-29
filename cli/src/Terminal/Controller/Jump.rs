//! The jump list: one list that finds Sessions, workspaces, Recipes and
//! commands by the words typed, narrowed by what it shows.
use super::*;
use crate::Workbench::Sidebar::{Place, State};

/// What the jump list shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum JumpScope {
    /// Everything; commands only once something is typed.
    #[default]
    All,
    /// Sessions, of one state when one is given.
    Sessions(Option<State>),
    Workspaces,
    Recipes,
    Commands,
}
impl JumpScope {
    /// Every scope in the order Tab goes through them.
    fn Cycle() -> Vec<Self> {
        let mut Cycle = vec![Self::All, Self::Sessions(None)];
        Cycle.extend(State::All.map(|State| Self::Sessions(Some(State))));
        Cycle.extend([Self::Workspaces, Self::Recipes, Self::Commands]);
        Cycle
    }
    /// The code the catalog names the kind of the scope by.
    pub fn Code(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Sessions(_) => "Sessions",
            Self::Workspaces => "Workspaces",
            Self::Recipes => "Recipes",
            Self::Commands => "Commands",
        }
    }
}
/// One row of the jump list.
pub(crate) enum JumpEntry<'a> {
    Session(&'a SessionRow),
    Workspace(Place),
    Recipe(&'a RecipeCard),
    Command(Menu::Choice),
}
impl JumpEntry<'_> {
    /// The kind, as the scopes name it, which heads its group.
    pub fn Kind(&self) -> JumpScope {
        match self {
            Self::Session(_) => JumpScope::Sessions(None),
            Self::Workspace(_) => JumpScope::Workspaces,
            Self::Recipe(_) => JumpScope::Recipes,
            Self::Command(_) => JumpScope::Commands,
        }
    }
}
impl App {
    /// The rows of the jump list: of the kinds the scope shows, each matching
    /// every word typed; Sessions the most urgent and then the newest first,
    /// workspaces in the sidebar's order, Recipes by ID, commands as the menu
    /// lists them. A query that starts with a slash finds commands only.
    pub(in crate::Terminal) fn JumpEntries(&self) -> Vec<JumpEntry<'_>> {
        let Query = self.SessionQuery.trim();
        let Commanding = Query.starts_with('/');
        let Words: Vec<String> = Query.split_whitespace().map(str::to_lowercase).collect();
        let Matches = |Haystack: &[Option<&str>]| {
            let Haystack = Haystack
                .iter()
                .flatten()
                .copied()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            Words.iter().all(|Word| Haystack.contains(Word.as_str()))
        };
        let Shows = |Kind: JumpScope| match (self.JumpScope, Kind) {
            _ if Commanding => Kind == JumpScope::Commands,
            (JumpScope::All, JumpScope::Commands) => !Query.is_empty(),
            (JumpScope::All, _) => true,
            (JumpScope::Sessions(_), JumpScope::Sessions(_)) => true,
            (Scope, Kind) => Scope == Kind,
        };
        let Places = self.Places();
        let mut Entries = Vec::new();
        if Shows(JumpScope::Sessions(None)) {
            let Chosen = match self.JumpScope {
                JumpScope::Sessions(Chosen) => Chosen,
                _ => None,
            };
            let mut Sessions: Vec<&SessionRow> = self
                .Sessions
                .iter()
                .filter(|Row| Chosen.is_none_or(|State| self.SessionState(Row) == State))
                .filter(|Row| {
                    let Workspace = Row.View["WorkspaceId"].as_str();
                    Matches(&[
                        self.Titles.get(&Row.Id).map(String::as_str),
                        Some(Row.Id.as_str()),
                        Row.View["Recipe"]["Id"].as_str(),
                        Workspace,
                        Places
                            .iter()
                            .find(|Place| Some(Place.Id.as_str()) == Workspace)
                            .map(|Place| Place.Name.as_str()),
                    ])
                })
                .collect();
            Sessions.sort_by(|A, B| {
                self.SessionState(B)
                    .cmp(&self.SessionState(A))
                    .then_with(|| {
                        B.View["CreatedAt"]
                            .as_str()
                            .cmp(&A.View["CreatedAt"].as_str())
                    })
            });
            Entries.extend(Sessions.into_iter().map(JumpEntry::Session));
        }
        if Shows(JumpScope::Workspaces) {
            Entries.extend(
                Places
                    .iter()
                    .filter(|Place| {
                        Matches(&[
                            Some(Place.Name.as_str()),
                            Some(Place.Id.as_str()),
                            Place.Device.as_deref(),
                        ])
                    })
                    .cloned()
                    .map(JumpEntry::Workspace),
            );
        }
        if Shows(JumpScope::Recipes) {
            let mut Recipes: Vec<&RecipeCard> = self
                .RecipeCards
                .iter()
                .filter(|Card| {
                    Matches(&[
                        Some(Card.Selection.Id.as_str()),
                        Card.Description.as_deref(),
                    ])
                })
                .collect();
            Recipes.sort_by(|A, B| A.Selection.Id.cmp(&B.Selection.Id));
            Entries.extend(Recipes.into_iter().map(JumpEntry::Recipe));
        }
        if Shows(JumpScope::Commands) {
            Entries.extend(self.ChoicesFor(Query).into_iter().map(JumpEntry::Command));
        }
        Entries
    }
    /// A key in the jump list: typing narrows it, Tab and Shift-Tab change
    /// what it shows, Ctrl-N makes a Session, Enter acts on the selected row.
    pub(super) fn SessionsKey(&mut self, Key: KeyEvent) -> Result<()> {
        let Narrowed = |App: &mut Self| {
            App.Selected = 0;
            App.DialogScroll = 0;
        };
        match Key.code {
            KeyCode::Char('n') if Key.modifiers == KeyModifiers::CONTROL => self.OpenCreation(),
            KeyCode::Char(Letter)
                if !Key.modifiers.intersects(
                    KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER,
                ) =>
            {
                if self.SessionQuery.len() < 256 {
                    self.SessionQuery.push(Letter);
                }
                Narrowed(self);
            }
            KeyCode::Backspace => {
                self.SessionQuery.pop();
                Narrowed(self);
            }
            KeyCode::Tab | KeyCode::BackTab => {
                let Cycle = JumpScope::Cycle();
                let Here = Cycle
                    .iter()
                    .position(|Scope| *Scope == self.JumpScope)
                    .expect("Every scope is in the cycle");
                let Step = if Key.code == KeyCode::Tab {
                    1
                } else {
                    Cycle.len() - 1
                };
                self.JumpScope = Cycle[(Here + Step) % Cycle.len()];
                Narrowed(self);
            }
            KeyCode::Up => self.Selected = self.Selected.saturating_sub(1),
            KeyCode::Down => {
                self.Selected = (self.Selected + 1).min(self.JumpEntries().len().saturating_sub(1))
            }
            // The list acts as shown, whatever else is in flight.
            KeyCode::Enter => self.Jump()?,
            _ => self.DialogKey(Key.code)?,
        }
        Ok(())
    }
    /// Acts on the selected row: opens the Session, shows the workspace's
    /// space, makes a Session of the Recipe, or runs the command.
    fn Jump(&mut self) -> Result<()> {
        enum Chosen {
            Session(String),
            Workspace(String),
            Recipe(RecipeSelection),
            Command(String, bool),
        }
        let Chosen = match self.JumpEntries().into_iter().nth(self.Selected) {
            Some(JumpEntry::Session(Row)) => Chosen::Session(Row.Id.clone()),
            Some(JumpEntry::Workspace(Place)) => Chosen::Workspace(Place.Id),
            Some(JumpEntry::Recipe(Card)) => Chosen::Recipe(Card.Selection.clone()),
            Some(JumpEntry::Command(Choice)) => Chosen::Command(Choice.Command, Choice.Skill),
            None => return Ok(()),
        };
        self.Dialog = Dialog::None;
        match Chosen {
            Chosen::Session(Id) => self.ChooseSession(Id),
            Chosen::Workspace(Id) => {
                self.Workbench.SelectWorkspace(&Id);
                self.WorkbenchChanged()?;
            }
            Chosen::Recipe(Recipe) => self.CreateWith(Recipe),
            Chosen::Command(Command, true) => {
                // A skill takes its arguments in the input.
                self.Editor.Replace(format!("{Command} "));
                self.HideSuggestions = true;
                self.Persist()?;
            }
            Chosen::Command(Command, false) => {
                self.FromMenu = true;
                let Result = self.CommandText(&Command);
                self.FromMenu = false;
                Result?;
            }
        }
        Ok(())
    }
}
