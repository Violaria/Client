use super::*;

pub(crate) struct Choice {
    pub Command: String,
    pub Label: String,
    /// A skill takes its arguments in the input.
    pub Skill: bool,
}

impl App {
    pub(super) fn ChooseSession(&mut self, Reference: String) {
        self.Selecting = true;
        self.SelectionEpoch = self.SelectionEpoch.wrapping_add(1);
        let Epoch = self.SelectionEpoch;
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            match crate::App::ResolveSession(&Client, &Reference, None).await {
                Ok(Id) => Reply {
                    Result: Client
                        .Request(Command::Session(SessionCommand::Snapshot(Id.clone())))
                        .await,
                    Request: Request::Selected(Epoch, Id),
                },
                Err(Error) => Reply {
                    Request: Request::Selected(Epoch, Reference),
                    Result: Err(Error),
                },
            }
        });
    }
    pub(super) fn OpenSessions(&mut self) {
        self.JumpScope = JumpScope::All;
        self.SessionQuery.clear();
        self.Dialog = Dialog::Sessions;
        self.DialogScroll = 0;
        self.Spawn(Request::Sessions, Command::Session(SessionCommand::List));
    }

    pub(super) fn OpenCreation(&mut self) {
        self.FirstMessage = None;
        self.CreationFromJump = matches!(self.Dialog, Dialog::Sessions);
        self.Dialog = Dialog::NewRecipe;
        self.Selected = 0;
        self.CreationRecipes.clear();
        self.CreationFaces.clear();
        self.CreationWorkspaces.clear();
        self.CreationEpoch = self.CreationEpoch.wrapping_add(1);
        let Epoch = self.CreationEpoch;
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            Reply {
                Request: Request::CreationCatalog(Epoch),
                Result: CreationCatalog(&Client).await,
            }
        });
    }

    pub(super) fn CreationKey(&mut self, Code: KeyCode) -> Result<()> {
        let Recipe = match &self.Dialog {
            Dialog::NewWorkspace(Recipe) => Some(Recipe.clone()),
            _ => None,
        };
        let Count = if Recipe.is_some() {
            self.CreationWorkspaces.len()
        } else {
            self.CreationRecipes.len()
        };
        match Code {
            KeyCode::Up => self.Selected = self.Selected.saturating_sub(1),
            KeyCode::Down => self.Selected = (self.Selected + 1).min(Count.saturating_sub(1)),
            KeyCode::Enter if !self.Creating && self.Selected < Count => {
                let Place = match Recipe {
                    Some(Recipe) => Some((Recipe, self.CreationWorkspaces[self.Selected].clone())),
                    // A Session created in a folder works in that folder.
                    None => self.Folder.as_ref().map(|Folder| {
                        let Recipe = self.CreationRecipes[self.Selected].clone();
                        (Recipe, Folder.Id.clone())
                    }),
                };
                if let Some((Recipe, WorkspaceId)) = Place {
                    self.CreateSession(Recipe, WorkspaceId);
                } else {
                    self.Dialog = Dialog::NewWorkspace(self.CreationRecipes[self.Selected].clone());
                    self.Selected = 0;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Makes a Session of a Recipe in a workspace and opens it once it exists.
    fn CreateSession(&mut self, Recipe: RecipeSelection, WorkspaceId: String) {
        self.Creating = true;
        self.Dialog = Dialog::None;
        self.Spawn(
            Request::Create,
            ArmillaryClientOrchestration::Sessions::Create(SessionCreate {
                Recipe,
                WorkspaceId,
                Model: None,
                Controls: None,
                Worktree: None,
                ApprovalMode: crate::ApprovalMode::ForNew(),
                Anonymous: crate::ApprovalMode::Anonymous(),
            }),
        );
    }
    /// Makes a Session of a Recipe: in the folder the interface was started
    /// in, else in the workspace chosen next.
    pub(super) fn CreateWith(&mut self, Recipe: RecipeSelection) {
        if let Some(Folder) = self.Folder.as_ref().map(|Folder| Folder.Id.clone()) {
            return self.CreateSession(Recipe, Folder);
        }
        self.FirstMessage = None;
        self.Dialog = Dialog::NewWorkspace(Recipe);
        self.Selected = 0;
        self.CreationWorkspaces.clear();
        self.CreationEpoch = self.CreationEpoch.wrapping_add(1);
        let Epoch = self.CreationEpoch;
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            Reply {
                Request: Request::CreationCatalog(Epoch),
                Result: CreationCatalog(&Client).await,
            }
        });
    }
    pub(super) fn ConsumeCommand(&mut self, Text: &str) -> Result<()> {
        if !self.FromMenu && self.Editor.Buffer.Text.trim() == Text {
            self.Editor.Replace(String::new());
            self.Persist()?;
        }
        Ok(())
    }

    pub(super) fn OpenMenu(&mut self) {
        self.MenuQuery.clear();
        self.MenuSelection = None;
        if !matches!(self.Dialog, Dialog::Menu) {
            self.MenuParent = Some(Box::new(std::mem::replace(&mut self.Dialog, Dialog::Menu)));
        }
        self.DialogScroll = 0;
    }

    pub fn Suggesting(&self) -> bool {
        let Text = &self.Editor.Buffer.Text;
        matches!(self.Dialog, Dialog::None)
            && !self.HideSuggestions
            && Text.starts_with('/')
            && !Text.starts_with("//")
            && !Text.contains('\n')
    }

    /// Before a suggestion is explicitly selected, navigation starts on the first row.
    pub fn MenuIndex(&self, Count: usize) -> usize {
        self.MenuSelection
            .map_or(0, |Index| Index.min(Count.saturating_sub(1)))
    }
    pub fn Choices(&self) -> Vec<Choice> {
        let Query = if matches!(self.Dialog, Dialog::Menu) {
            &self.MenuQuery
        } else {
            &self.Editor.Buffer.Text
        };
        self.ChoicesFor(Query)
    }
    /// The commands whose command or label contains the query, a leading slash aside.
    pub(crate) fn ChoicesFor(&self, Query: &str) -> Vec<Choice> {
        let Query = Query.trim_start_matches('/').to_lowercase();
        let mut Choices = Vec::new();
        let mut Add = |Command: &str, Label: String, Skill| {
            if Command.to_lowercase().contains(&Query) || Label.to_lowercase().contains(&Query) {
                Choices.push(Choice {
                    Command: Command.into(),
                    Label,
                    Skill,
                });
            }
        };
        for (Command, Label) in [
            ("/session list", M::Sessions),
            ("/assistant", M::Sessions),
            ("/session create", M::Create),
            ("/workbench split right", M::WorkbenchSplitRight),
            ("/workbench split down", M::WorkbenchSplitDown),
            ("/draft", M::RecipeEditorTitle),
            ("/draft get", M::RecipeEditorShow),
            ("/draft validate", M::RecipeEditorValidate),
            ("/draft catalog", M::RecipeEditorCatalog),
            ("/gateway list Routes", M::GatewayRoutes),
            ("/mcp list", M::McpTitle),
            ("/hooks", M::HookTitle),
            ("/permissions", M::PermissionRuleTitle),
            ("/phones", M::HandoffTitle),
            ("/research providers", M::ResearchTitle),
            ("/theme", M::TuiTheme),
            ("/color-mode", M::TuiColorMode),
            ("/location", M::CommandLocation),
            ("/language", M::Language),
            ("/status", M::StatusCommand),
            ("/stats", M::StatisticsCommand),
            ("/release-notes", M::ReleaseNotes),
            ("/think-back", M::ReviewCommand),
            ("/color", M::TuiInputColor),
            ("/vim", M::TuiVim),
            ("/statusline", M::TuiStatusLine),
            ("/title", M::TitleCommand),
            ("/ps", M::ProcessesTitle),
            ("/stop", M::StopProcesses),
            ("/keybindings", M::TuiKeybindings),
            ("/help", M::Help),
        ] {
            Add(Command, self.Locale.T(Label), false);
        }
        if self.UnresolvedRun().is_some() {
            Add("/resolve", self.Locale.T(M::RunResolve), true);
        }
        if self.WorkingFolder().is_some() {
            for (Command, Label) in crate::App::Desk::Commands {
                Add(Command, self.Locale.T(Label), false);
            }
        }
        if self.Session.is_some() {
            for (Command, Label) in [
                ("/session context", M::TuiContextUsage),
                ("/settings", M::SessionSettings),
                ("/approve auto", M::ApprovalModeAuto),
                ("/approve all", M::ApprovalModeApproveAll),
                ("/approve ask", M::ApprovalModeAsk),
                ("/plan", M::ApprovalModePlan),
                ("/messages wake", M::SessionMessagesWake),
                ("/messages hold", M::SessionMessagesHold),
                ("/messages off", M::SessionMessagesOff),
                ("/job list", M::Jobs),
                ("/rename", M::SessionRename),
                ("/tag", M::SessionTag),
                ("/worktree use", M::SessionMove),
                ("/worktree leave", M::SessionLeave),
                ("/fork", M::ForkSession),
                ("/side", M::SideConversation),
                ("/btw", M::SideConversation),
                ("/model", M::ModelCommand),
                ("/review", M::ReviewChanges),
                ("/recap", M::RecapCommand),
                ("/goal", M::GoalCommand),
                ("/archive", M::SessionArchive),
                ("/delete", M::SessionDelete),
                ("/copy", M::CopyReply),
                ("/export", M::ExportSession),
                ("/proactive", M::Crons),
                ("/workflows", M::Workflow),
                ("/input list", M::Inputs),
                ("/agent list", M::Agents),
                ("/cron list", M::Crons),
                ("/capability list", M::Composition),
                ("/candidate list", M::Candidates),
                ("/skill list", M::SkillCommands),
            ] {
                Add(Command, self.Locale.T(Label), false);
            }
            if let Some(Skills) = self
                .Snapshot()
                .and_then(|Snapshot| Snapshot["ConfigSnapshot"]["SkillDefinitions"].as_object())
            {
                for (Name, Skill) in Skills {
                    if Skill["UserInvocable"] != false {
                        Add(
                            &format!("/{Name}"),
                            Skill["Description"]
                                .as_str()
                                .map_or_else(String::new, str::to_owned),
                            true,
                        );
                    }
                }
            }
        }
        Choices
    }

    pub(super) fn MenuKey(&mut self, Key: KeyEvent) -> Result<()> {
        if let KeyCode::Char(C) = Key.code
            && !Key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER)
        {
            if self.MenuQuery.len() < 256 {
                self.MenuQuery.push(C);
            }
            self.MenuSelection = None;
        } else if Key.code == KeyCode::Backspace && Key.modifiers.is_empty() {
            self.MenuQuery.pop();
            self.MenuSelection = None;
        } else if Key.modifiers.is_empty()
            && (Key.code != KeyCode::Enter
                || self.PasteUntil.is_none_or(|Until| Instant::now() >= Until))
        {
            self.ChoiceKey(Key.code)?;
        }
        Ok(())
    }

    /// An unselected typed slash command keeps its own argument and error semantics.
    pub(super) fn ChoiceKey(&mut self, Code: KeyCode) -> Result<bool> {
        if !matches!(
            Code,
            KeyCode::Enter | KeyCode::Tab | KeyCode::Up | KeyCode::Down
        ) {
            return Ok(false);
        }
        let Modal = matches!(self.Dialog, Dialog::Menu);
        if Code == KeyCode::Enter
            && !Modal
            && self.MenuSelection.is_none()
            && self.Editor.Buffer.Text != "/"
        {
            return Ok(false);
        }
        let Choices = self.Choices();
        if Choices.is_empty() {
            return Ok(false);
        }
        let Last = Choices.len() - 1;
        let Index = self.MenuIndex(Choices.len());
        match Code {
            KeyCode::Up => self.MenuSelection = Some(Index.saturating_sub(1)),
            KeyCode::Down => self.MenuSelection = Some((Index + 1).min(Last)),
            _ => {
                let Choice = &Choices[Index];
                self.Dialog = Dialog::None;
                self.MenuSelection = None;
                if Choice.Skill || Code == KeyCode::Tab {
                    let Tail = if Modal {
                        self.Editor.Buffer.Text.as_str()
                    } else {
                        ""
                    };
                    let Text = format!("{} {Tail}", Choice.Command);
                    if Text.len() > super::super::Editor::MaxInput {
                        return Err(Failure::New("Terminal.Limit", "Draft too large"));
                    }
                    self.Editor.Replace(Text);
                    self.HideSuggestions = true;
                    self.Persist()?;
                } else {
                    if !Modal {
                        self.Editor.Replace(String::new());
                        self.Persist()?;
                    }
                    self.FromMenu = Modal;
                    let Result = self.CommandText(&Choice.Command);
                    self.FromMenu = false;
                    Result?;
                }
            }
        }
        Ok(true)
    }
}

/// Every Recipe of the Host, page by page.
pub(super) async fn AllRecipes(
    Client: &ClientPort,
) -> Result<Vec<ArmillaryProtocol::RecipeContract>> {
    let mut Recipes = Vec::new();
    let mut After: Option<String> = None;
    loop {
        let Page: ArmillaryProtocol::RecipeList = crate::Wire::Decode(
            &Client
                .Request(Command::ClientApi(Box::new(ClientApiCommand::Recipes {
                    After: After.clone(),
                })))
                .await?,
        )?;
        Recipes.extend(Page.Items);
        let Some(Next) = Page.Next else {
            break;
        };
        if After.as_ref().is_some_and(|Previous| Previous >= &Next) {
            return Err(Failure::New(
                "Protocol.Invalid",
                "Recipe cursor did not advance",
            ));
        }
        After = Some(Next);
    }
    Ok(Recipes)
}

async fn CreationCatalog(Client: &ClientPort) -> Result<Value> {
    let Workspaces = Client
        .Request(Command::Host(HostCommand::Workspaces))
        .await?;
    let Workspaces: Vec<String> = crate::Wire::Decode(&Workspaces["Workspaces"])?;
    let Named = crate::Registry::Feature::NamedRecipeBranches.ProvidedBy(&Client.Discover().await?);
    let Recipes: Vec<_> = AllRecipes(Client)
        .await?
        .into_iter()
        .map(|Entry| {
            let Display = Entry.Display.as_ref();
            (
                RecipeSelection {
                    Id: Entry.Recipe.Id.clone(),
                    Revision: (!Named).then_some(Entry.Recipe.Revision),
                },
                super::RecipeFace {
                    Color: Display.and_then(|Display| Display.Color.clone()),
                    Description: Display.and_then(|Display| Display.Description.clone()),
                },
            )
        })
        .collect();
    Ok(json!((Recipes, Workspaces)))
}
