use super::*;

pub(crate) struct Choice {
    pub command: String,
    pub label: String,
    skill: bool,
}

impl App {
    pub(super) fn chooseSession(&mut self, reference: String) {
        self.selecting = true;
        self.selectionEpoch = self.selectionEpoch.wrapping_add(1);
        let epoch = self.selectionEpoch;
        let client = self.client.clone();
        self.jobs.spawn(async move {
            match crate::App::resolveSession(&client, &reference, None).await {
                Ok(id) => Reply {
                    result: client
                        .request(Command::Session(SessionCommand::Snapshot(id.clone())))
                        .await,
                    request: Request::Selected(epoch, id),
                },
                Err(error) => Reply {
                    request: Request::Selected(epoch, reference),
                    result: Err(error),
                },
            }
        });
    }
    pub(super) fn openSessions(&mut self) {
        self.dialog = Dialog::Sessions;
        self.dialogScroll = 0;
        self.spawn(Request::Sessions, Command::Session(SessionCommand::List));
    }

    pub(super) fn openCreation(&mut self) {
        self.firstMessage = None;
        self.dialog = Dialog::NewRecipe;
        self.selected = 0;
        self.creationRecipes.clear();
        self.creationWorkspaces.clear();
        self.creationEpoch = self.creationEpoch.wrapping_add(1);
        let epoch = self.creationEpoch;
        let client = self.client.clone();
        self.jobs.spawn(async move {
            Reply {
                request: Request::CreationCatalog(epoch),
                result: creationCatalog(&client).await,
            }
        });
    }

    pub(super) fn creationKey(&mut self, code: KeyCode) -> Result<()> {
        let recipe = match &self.dialog {
            Dialog::NewWorkspace(recipe) => Some(recipe.clone()),
            _ => None,
        };
        let count = if recipe.is_some() {
            self.creationWorkspaces.len()
        } else {
            self.creationRecipes.len()
        };
        match code {
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected = (self.selected + 1).min(count.saturating_sub(1)),
            KeyCode::Enter if !self.creating && self.selected < count => {
                let place = match recipe {
                    Some(recipe) => Some((recipe, self.creationWorkspaces[self.selected].clone())),
                    // A Session created in a folder works in that folder.
                    None => self.folder.as_ref().map(|folder| {
                        let recipe = self.creationRecipes[self.selected].clone();
                        (recipe, folder.id.clone())
                    }),
                };
                if let Some((recipe, workspaceId)) = place {
                    self.creating = true;
                    self.dialog = Dialog::None;
                    self.spawn(
                        Request::Create,
                        Command::Session(SessionCommand::Create(SessionCreate {
                            recipe,
                            workspaceId,
                            model: None,
                            controls: None,
                            worktree: None,
                            approvalMode: crate::ApprovalMode::forNew(),
                            anonymous: crate::ApprovalMode::anonymous(),
                        })),
                    );
                } else {
                    self.dialog = Dialog::NewWorkspace(self.creationRecipes[self.selected].clone());
                    self.selected = 0;
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn consumeCommand(&mut self, text: &str) -> Result<()> {
        if !self.fromMenu && self.editor.buffer.text.trim() == text {
            self.editor.replace(String::new());
            self.persist()?;
        }
        Ok(())
    }

    pub(super) fn openMenu(&mut self) {
        self.menuQuery.clear();
        self.menuSelection = None;
        if !matches!(self.dialog, Dialog::Menu) {
            self.menuParent = Some(Box::new(std::mem::replace(&mut self.dialog, Dialog::Menu)));
        }
        self.dialogScroll = 0;
    }

    pub fn suggesting(&self) -> bool {
        let text = &self.editor.buffer.text;
        matches!(self.dialog, Dialog::None)
            && !self.hideSuggestions
            && text.starts_with('/')
            && !text.starts_with("//")
            && !text.contains('\n')
    }

    /// Before a suggestion is explicitly selected, navigation starts on the first row.
    pub fn menuIndex(&self, count: usize) -> usize {
        self.menuSelection
            .map_or(0, |index| index.min(count.saturating_sub(1)))
    }
    pub fn choices(&self) -> Vec<Choice> {
        let query = if matches!(self.dialog, Dialog::Menu) {
            &self.menuQuery
        } else {
            &self.editor.buffer.text
        };
        let query = query.trim_start_matches('/').to_lowercase();
        let mut choices = Vec::new();
        let mut add = |command: &str, label: String, skill| {
            if command.to_lowercase().contains(&query) || label.to_lowercase().contains(&query) {
                choices.push(Choice {
                    command: command.into(),
                    label,
                    skill,
                });
            }
        };
        for (command, label) in [
            ("/session list", M::Sessions),
            ("/assistant", M::Sessions),
            ("/session create", M::Create),
            ("/workbench split right", M::WorkbenchSplitRight),
            ("/workbench split down", M::WorkbenchSplitDown),
            ("/draft", M::RecipeEditorTitle),
            ("/draft get", M::RecipeEditorShow),
            ("/draft validate", M::RecipeEditorValidate),
            ("/draft catalog", M::RecipeEditorCatalog),
            ("/gateway list routes", M::GatewayRoutes),
            ("/mcp list", M::McpTitle),
            ("/hooks", M::HookTitle),
            ("/permissions", M::PermissionRuleTitle),
            ("/research providers", M::ResearchTitle),
            ("/theme", M::TuiTheme),
            ("/color-mode", M::TuiColorMode),
            ("/language", M::Language),
            ("/status", M::StatusCommand),
            ("/stats", M::StatisticsCommand),
            ("/release-notes", M::ReleaseNotes),
            ("/think-back", M::ReviewCommand),
            ("/color", M::TuiInputColor),
            ("/vim", M::TuiVim),
            ("/statusline", M::TuiStatusLine),
            ("/keybindings", M::TuiKeybindings),
            ("/help", M::Help),
        ] {
            add(command, self.locale.t(label), false);
        }
        if self.unresolvedRun().is_some() {
            add("/resolve", self.locale.t(M::RunResolve), true);
        }
        if self.workingFolder().is_some() {
            for (command, label) in crate::App::Desk::COMMANDS {
                add(command, self.locale.t(label), false);
            }
        }
        if self.session.is_some() {
            for (command, label) in [
                ("/session context", M::TuiContextUsage),
                ("/settings", M::SessionSettings),
                ("/approve auto", M::ApprovalModeAuto),
                ("/approve all", M::ApprovalModeApproveAll),
                ("/approve ask", M::ApprovalModeAsk),
                ("/plan", M::ApprovalModePlan),
                ("/job list", M::Jobs),
                ("/rename", M::SessionRename),
                ("/tag", M::SessionTag),
                ("/worktree use", M::SessionMove),
                ("/worktree leave", M::SessionLeave),
                ("/fork", M::ForkSession),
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
                add(command, self.locale.t(label), false);
            }
            if let Some(skills) = self
                .snapshot()
                .and_then(|snapshot| snapshot["configSnapshot"]["skillDefinitions"].as_object())
            {
                for (name, skill) in skills {
                    if skill["userInvocable"] != false {
                        add(
                            &format!("/{name}"),
                            skill["description"]
                                .as_str()
                                .map_or_else(String::new, str::to_owned),
                            true,
                        );
                    }
                }
            }
        }
        choices
    }

    pub(super) fn menuKey(&mut self, key: KeyEvent) -> Result<()> {
        if let KeyCode::Char(c) = key.code
            && !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER)
        {
            if self.menuQuery.len() < 256 {
                self.menuQuery.push(c);
            }
            self.menuSelection = None;
        } else if key.code == KeyCode::Backspace && key.modifiers.is_empty() {
            self.menuQuery.pop();
            self.menuSelection = None;
        } else if key.modifiers.is_empty()
            && (key.code != KeyCode::Enter
                || self.pasteUntil.is_none_or(|until| Instant::now() >= until))
        {
            self.choiceKey(key.code)?;
        }
        Ok(())
    }

    /// An unselected typed slash command keeps its own argument and error semantics.
    pub(super) fn choiceKey(&mut self, code: KeyCode) -> Result<bool> {
        if !matches!(
            code,
            KeyCode::Enter | KeyCode::Tab | KeyCode::Up | KeyCode::Down
        ) {
            return Ok(false);
        }
        let modal = matches!(self.dialog, Dialog::Menu);
        if code == KeyCode::Enter
            && !modal
            && self.menuSelection.is_none()
            && self.editor.buffer.text != "/"
        {
            return Ok(false);
        }
        let choices = self.choices();
        if choices.is_empty() {
            return Ok(false);
        }
        let last = choices.len() - 1;
        let index = self.menuIndex(choices.len());
        match code {
            KeyCode::Up => self.menuSelection = Some(index.saturating_sub(1)),
            KeyCode::Down => self.menuSelection = Some((index + 1).min(last)),
            _ => {
                let choice = &choices[index];
                self.dialog = Dialog::None;
                self.menuSelection = None;
                if choice.skill || code == KeyCode::Tab {
                    let tail = if modal {
                        self.editor.buffer.text.as_str()
                    } else {
                        ""
                    };
                    let text = format!("{} {tail}", choice.command);
                    if text.len() > super::super::Editor::MAX_INPUT {
                        return Err(Failure::new("terminal.limit", "Draft too large"));
                    }
                    self.editor.replace(text);
                    self.hideSuggestions = true;
                    self.persist()?;
                } else {
                    if !modal {
                        self.editor.replace(String::new());
                        self.persist()?;
                    }
                    self.fromMenu = modal;
                    let result = self.commandText(&choice.command);
                    self.fromMenu = false;
                    result?;
                }
            }
        }
        Ok(true)
    }
}

async fn creationCatalog(client: &ClientPort) -> Result<Value> {
    let workspaces = client
        .request(Command::Host(HostCommand::Workspaces))
        .await?;
    let workspaces: Vec<String> = crate::Wire::decode(&workspaces["workspaces"])?;
    let named = crate::Registry::Feature::NamedRecipeBranches.providedBy(&client.discover().await?);
    let mut recipes = Vec::new();
    let mut after: Option<String> = None;
    loop {
        let page: ArmillaryProtocol::RecipeList = crate::Wire::decode(
            &client
                .request(Command::ClientApi(Box::new(ClientApiCommand::Recipes {
                    after: after.clone(),
                })))
                .await?,
        )?;
        recipes.extend(page.items.into_iter().map(|entry| RecipeSelection {
            id: entry.recipe.id,
            revision: (!named).then_some(entry.recipe.revision),
        }));
        let Some(next) = page.next else {
            break;
        };
        if after.as_ref().is_some_and(|previous| previous >= &next) {
            return Err(Failure::new(
                "protocol.invalid",
                "Recipe cursor did not advance",
            ));
        }
        after = Some(next);
    }
    Ok(json!((recipes, workspaces)))
}
