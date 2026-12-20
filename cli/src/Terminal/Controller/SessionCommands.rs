//! The commands that work on the selected Session as a whole: its model, a
//! review of its folder's changes, a side conversation, a recap, its goal,
//! and archiving or deleting it.
use super::*;
use ArmillaryClientOrchestration::Slash::Same;
use ArmillaryProtocol::SessionSettingsView;

/// What `/review` asks of the Session.
const ReviewPrompt: &str = "Review the uncommitted changes in this Session's folder. Read them with `git status` and `git diff HEAD`, including untracked files, and read the surrounding code where a change depends on it.\n\
Report the problems you find: bugs, regressions, unhandled errors, security issues and departures from the project's conventions. Give each problem its file and line and a short explanation, and order them by severity.\n\
Leave the files unchanged. When there are no changes, or the changes have no problems, say so.";
/// What `/recap` asks of the Session.
const RecapPrompt: &str = "Summarize this conversation so far in a few short paragraphs: the goal, what has been done, the decisions made and what remains open. Answer from the conversation itself, without calling tools, in the language of the conversation.";
/// What `/goal TEXT` asks of the Session; the goal follows.
const GoalPrompt: &str = "Record the goal below with TaskMemo: write it as the memo's summary and the steps toward it as the memo's plan and tasks. Then work toward the goal until it is reached, keeping the memo's tasks current.\n\nGoal: ";

impl App {
    /// The commands of this file, when `text` is one of them.
    pub(super) fn SessionTextCommand(&mut self, Text: &str) -> Result<bool> {
        let (Head, Rest) = crate::Present::FirstWord(Text);
        let Rest = Rest.trim();
        let Name = Head.trim_start_matches('/').to_lowercase();
        if !Head.starts_with('/') || self.SkillNamed(&Name) {
            return Ok(false);
        }
        match Name.as_str() {
            "model" => {
                self.ModelCommand(Rest)?;
                self.ConsumeCommand(Text)?;
            }
            "review" => self.Ask(ReviewPrompt, Rest)?,
            "recap" => self.Ask(RecapPrompt, Rest)?,
            "side" | "btw" => {
                self.ForkSession(Rest.to_owned(), true)?;
                self.ConsumeCommand(Text)?;
            }
            "goal" if Rest.is_empty() => {
                self.SelectedSession()?;
                let Memo = self
                    .Snapshot()
                    .map_or(Value::Null, |Snapshot| Snapshot["TaskMemo"].clone());
                self.OpenPage(
                    self.Locale.T(M::GoalTitle),
                    crate::Views::TaskMemo(&self.Locale, &Memo),
                    None,
                );
                self.ConsumeCommand(Text)?;
            }
            "goal" => {
                self.SelectedSession()?;
                self.Ask(&format!("{GoalPrompt}{Rest}"), "")?;
            }
            "archive" if Rest.is_empty() => {
                let Session = self.SelectedSession()?;
                self.Spawn(
                    Request::Archived(Session.clone()),
                    ArmillaryClientOrchestration::Sessions::File(Session, "Archive"),
                );
                self.ConsumeCommand(Text)?;
            }
            "delete" if Rest.is_empty() => {
                self.SelectedSession()?;
                self.Dialog = Dialog::Delete;
                self.ConsumeCommand(Text)?;
            }
            "title" => {
                self.TitleCommand(Rest)?;
                self.ConsumeCommand(Text)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    /// Whether the selected Session has a skill the person calls by `name`,
    /// which then stands before the command of that name.
    fn SkillNamed(&self, Name: &str) -> bool {
        self.Snapshot().is_some_and(|Snapshot| {
            Snapshot["ConfigSnapshot"]["SkillDefinitions"]
                .get(Name)
                .is_some_and(|Skill| Skill["UserInvocable"] != false)
        })
    }
    /// Sends `prompt` as the person's message, with what they added after the command.
    fn Ask(&mut self, Prompt: &str, Added: &str) -> Result<()> {
        let Message = if Added.is_empty() {
            Prompt.to_owned()
        } else {
            format!("{Prompt}\n\nThe operator adds: {Added}")
        };
        self.Editor.Replace(Message);
        self.Submit(false)
    }
    pub(super) fn PickerIndex(&mut self, Index: usize) {
        if let Dialog::Picker(Picker) = &mut self.Dialog {
            Picker.Index = Index;
        }
    }
    /// `/model`: the choices of model and reasoning effort; `/model ROUTE`
    /// starts a Session on that route; `/model effort VALUE` sets the
    /// reasoning effort of the Session's next Runs.
    fn ModelCommand(&mut self, Rest: &str) -> Result<()> {
        let Session = self.SelectedSession()?;
        let Words: Vec<_> = Rest.split_whitespace().collect();
        match Words.as_slice() {
            [] => {
                self.Notice = self.Locale.T(M::Loading);
                self.Spawn(
                    Request::ModelChoices(Session.clone()),
                    Command::Session(SessionCommand::Settings(Session)),
                );
            }
            [Word, Value] if Same(Word, "Effort") => {
                self.SetCommand("reasoningEffort".into(), (*Value).to_owned())?;
            }
            [Route] => self.StartOnRoute(Route)?,
            _ => {
                return Err(Failure::New(
                    "Terminal.Command",
                    "Usage: /model [ROUTE | effort VALUE]",
                ));
            }
        }
        Ok(())
    }
    /// The route the selected Session calls.
    fn CurrentRoute(&self) -> Option<String> {
        let Snapshot = self.Snapshot()?;
        Snapshot["Session"]["Model"]["Id"]
            .as_str()
            .or_else(|| Snapshot["ConfigSnapshot"]["Recipe"]["ModelRoute"]["Id"].as_str())
            .map(str::to_owned)
    }
    /// Starts a Session with the selected Session's Recipe in its workspace,
    /// calling `route`, and opens it.
    fn StartOnRoute(&mut self, Route: &str) -> Result<()> {
        let Snapshot = self
            .Snapshot()
            .ok_or_else(|| Failure::New("Argument.Session", "Select a Session"))?;
        let Session = &Snapshot["Session"];
        let Request = SessionCreate {
            Recipe: RecipeSelection {
                Id: crate::Wire::Text(&Session["Recipe"], "Id")?.to_owned(),
                Revision: None,
            },
            WorkspaceId: crate::Wire::Text(Session, "WorkspaceId")?.to_owned(),
            Model: Some(Route.to_owned()),
            Controls: None,
            Worktree: None,
            ApprovalMode: crate::ApprovalMode::ForNew(),
            Anonymous: crate::ApprovalMode::Anonymous(),
        };
        self.Creating = true;
        self.Spawn(
            Request::Create,
            ArmillaryClientOrchestration::Sessions::Create(Request),
        );
        Ok(())
    }
    /// Opens the choices of `/model` once the Session's controls are read.
    pub(super) fn ModelChoices(&mut self, Session: &str, Value: Value) -> Result<()> {
        if self.Session.as_deref() != Some(Session) {
            return Ok(());
        }
        let View: SessionSettingsView = crate::Wire::Decode(&Value)?;
        self.Notice.clear();
        let Current = self.CurrentRoute();
        let mut Rows = Vec::new();
        let Routes = self
            .Snapshot()
            .and_then(|Snapshot| {
                Snapshot["ConfigSnapshot"]["Recipe"]["ModelSelection"]["Routes"].as_array()
            })
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|Route| Some(*Route) != Current.as_deref())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        for Route in Routes {
            Rows.push((
                self.Locale.T(M::ModelChoiceRoute { Model: &Route }),
                format!("/model {Route}"),
            ));
        }
        if let Some(Values) = View
            .Controls
            .get("reasoningEffort")
            .and_then(|Control| Control.Values.clone())
        {
            let Chosen = View
                .Settings
                .Controls
                .get("reasoningEffort")
                .and_then(Value::as_str)
                .map(str::to_owned);
            for Effort in Values.iter().map(String::as_str).chain(["Default"]) {
                let Label = if Effort == "Default" {
                    self.Locale.T(M::ModelChoiceEffortDefault)
                } else {
                    self.Locale.T(M::ModelChoiceEffort { Value: Effort })
                };
                let Mark = if Chosen.as_deref() == Some(Effort)
                    || (Effort == "Default" && Chosen.is_none())
                {
                    " ✓"
                } else {
                    ""
                };
                Rows.push((format!("{Label}{Mark}"), format!("/model effort {Effort}")));
            }
        }
        if Rows.is_empty() {
            self.Notice = self.Locale.T(M::ModelNoChoices);
            return Ok(());
        }
        let Title = match &Current {
            Some(Model) => self.Locale.T(M::ModelTitleCurrent { Model }),
            None => self.Locale.T(M::ModelTitle),
        };
        self.Dialog = Dialog::Picker(Box::new(Picker {
            Title,
            Rows,
            Index: 0,
        }));
        self.DialogScroll = 0;
        Ok(())
    }
    /// Deletes the selected Session, closing it first when it is open.
    pub(super) fn DeleteSession(&mut self) -> Result<()> {
        let Session = self.SelectedSession()?;
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            Reply {
                Result: ArmillaryClientOrchestration::Sessions::Delete(&Client, Session.clone())
                    .await,
                Request: Request::Deleted(Session),
            }
        });
        Ok(())
    }
    /// After a deletion the pane that showed the Session lists what asks for attention.
    pub(super) fn Deleted(&mut self, Session: &str) -> Result<()> {
        self.Notice = self.Locale.T(M::SessionDeleted {
            Id: crate::Present::ShortId(Session),
        });
        self.Withdrawn(Session)
    }
    /// A Session a pane showed is no longer visible: it was deleted
    /// elsewhere, or its workspace was unmounted.
    pub(super) fn Vanished(&mut self, Session: &str) -> Result<()> {
        self.Followers.remove(Session);
        self.Notice = self.Locale.T(M::SessionNotFound);
        self.Withdrawn(Session)?;
        self.Spawn(Request::Sessions, Command::Session(SessionCommand::List));
        Ok(())
    }
    fn Withdrawn(&mut self, Session: &str) -> Result<()> {
        self.Titles.remove(Session);
        if self.LastSession.as_deref() == Some(Session) {
            self.LastSession = None;
        }
        if self.Viewing() == Some(Session) {
            self.Workbench.Show(crate::Workbench::View::Attention);
        }
        self.WorkbenchChanged()
    }
}
