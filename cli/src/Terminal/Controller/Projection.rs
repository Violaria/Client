use super::*;
use crate::{
    Present::{Role, Text},
    Terminal::{
        Style::{Paragraph, Shown},
        ToolPresentation::{self, Made, ToolWork},
    },
    Wire::{OptionalText, Text},
};
/// The key of text that belongs to no Run: the Protocol leaves `Event.runId` optional.
const NoRun: &str = "";
impl App {
    pub(super) fn SetSnapshot(&mut self, Snapshot: Value) -> Result<()> {
        let Id = Snapshot["Session"]["Id"]
            .as_str()
            .ok_or_else(|| Failure::New("Protocol.Invalid", "Missing session"))?
            .to_string();
        self.Select(&Id, Some(Snapshot))
    }
    /// Selects a Session: its draft, its pending work and the pane showing
    /// it. A fresh snapshot replaces the one followed.
    pub(super) fn Select(&mut self, Id: &str, Snapshot: Option<Value>) -> Result<()> {
        if let Some(Snapshot) = Snapshot {
            ValidateSnapshot(&Snapshot, Id)?;
            self.Admit(Snapshot, Id)?;
        }
        if self.Session.as_deref() != Some(Id) {
            self.SelectionEpoch = self.SelectionEpoch.wrapping_add(1);
            self.Selecting = false;
            self.Persist()?;
            let (Store, mut Draft) = DraftStore::Open(&self.Directory, &self.Scope, Id)?;
            if self.Session.is_none() {
                self.Store.Transfer(&mut self.Draft, &Store, &mut Draft)?;
            }
            self.Store = Store;
            self.Editor = Editor::New(Draft.Text.clone());
            self.Draft = Draft;
            self.HistoryIndex = None;
            self.Scroll = 0;
            self.CronView = None;
            self.AgentView = None;
            self.CandidateView = None;
            self.CandidateQuery = None;
            self.CandidateEpoch = self.CandidateEpoch.wrapping_add(1);
            self.AgentQuery = None;
            self.CronHistory = false;
            self.TaskList.clear();
            self.TaskDetail = None;
            self.TaskId = None;
            self.TaskOutput = JobOutput::default();
        }
        self.Session = Some(Id.into());
        self.Pending = Submission::Open(&StateDirectory()?, &self.Scope, Id)?
            .Pending()?
            .is_some()
            || self.InputPending(Id)?
            || self.CronPending(Id)?
            || self.AgentPending(Id)?
            || self.CandidatePending(Id)?;
        // The Session shows in the space of its workspace.
        let Workspace = self
            .Projection(Id)
            .and_then(|Projection| Projection.State.Snapshot()["Session"]["WorkspaceId"].as_str())
            .map(String::from);
        let View = crate::Workbench::View::Session { Session: Id.into() };
        if self.Viewing() != Some(Id) {
            match &Workspace {
                Some(Workspace) => self.Workbench.Open(Workspace, View),
                None => self.Workbench.Reveal(View),
            }
        } else if let Some(Workspace) = &Workspace {
            self.Workbench.Bind(Workspace);
        }
        self.WorkbenchChanged()
    }
    /// Rebuilds the transcript of each followed Session that changed.
    pub(in crate::Terminal) fn Rebuild(&mut self) -> Result<()> {
        for Follower in self.Followers.values_mut() {
            if let Some(Projection) = &mut Follower.Projection {
                Projection.Rebuild(
                    &self.Locale,
                    &self.Tools,
                    self.Details,
                    self.Web.as_deref(),
                    &self.RecipeColours,
                )?;
            }
        }
        Ok(())
    }
}
/// One Session as a pane shows it: the snapshot the boundary admitted, the
/// events applied to it since, and the transcript drawn from both.
pub(crate) struct SessionProjection {
    pub State: ArmillaryClientOrchestration::Conversation,
    ResearchProgress: BTreeMap<String, String>,
    Dirty: bool,
    pub Transcript: Document,
}
impl SessionProjection {
    /// A projection of the snapshot of `session`; returns it with the cursor
    /// to observe after.
    pub fn New(Snapshot: Value, Session: &str) -> Result<(Self, u64)> {
        let (State, Cursor) =
            ArmillaryClientOrchestration::Conversation::FromSnapshot(Snapshot, Session)?;
        Ok((
            Self {
                State,
                ResearchProgress: BTreeMap::new(),
                Dirty: true,
                Transcript: Document::default(),
            },
            Cursor,
        ))
    }
    pub fn Invalidate(&mut self) {
        self.Dirty = true;
    }
    /// Applies one observed update; returns the notice it gives, if any.
    pub fn Apply(
        &mut self,
        Update: Update,
        Locale: &Locale,
        Tools: &ToolCatalog,
    ) -> Result<Option<String>> {
        let mut Notice = None;
        let Notices = match Update {
            Update::Reconnecting => self.State.Apply(Update::Reconnecting)?,
            Update::Snapshot(Value) => {
                let Notices = self.State.ReplaceSnapshot(Value)?;
                self.ResearchProgress.clear();
                Notices
            }
            Update::Event(Event) => {
                let Payload = &Event.Payload;
                let Run = Event.RunId.as_ref().map_or(NoRun, String::as_str);
                if let Some(Progress) =
                    crate::Research::Progress(&Event.Type, Payload, Locale, Tools)?
                {
                    // The notice shows the heading of the progress text.
                    Notice = Some(Progress.lines().next().unwrap_or_default().into());
                    let Call = if Event.Type == "Tool.Intent" {
                        Text(&Payload["Call"], "Id")?
                    } else {
                        Text(Payload, "CallId")?
                    };
                    let Key = format!("{Run}:{Call}");
                    if Event.Type == "Tool.Intent" {
                        self.ResearchProgress.insert(Key, Progress);
                    } else {
                        self.ResearchProgress.remove(&Key);
                    }
                }

                if Event.Type == "Run.State" {
                    let State = Text(&Event.Payload, "State")?;
                    if self.State.Snapshot()["Runs"]
                        .as_array()
                        .expect("Runs")
                        .iter()
                        .any(|View| Event.RunId.as_deref().is_some_and(|Id| View["Id"] == Id))
                    {
                        if Terminal(State) {
                            let Prefix = format!("{Run}:");
                            self.ResearchProgress
                                .retain(|Key, _| !Key.starts_with(&Prefix));
                        }
                        if State == "ReconcileRequired" {
                            Notice = Some(Locale.T(M::RunUnresolved));
                        }
                    }
                }
                self.State.Apply(Update::Event(Event))?
            }
        };
        for Change in Notices {
            use ArmillaryClientOrchestration::Sessions::Notice as Change;
            Notice = Some(match Change {
                Change::Reconnecting => Locale.T(M::Reconnect),
                Change::Resynchronized => Locale.T(M::Resynchronized),
                Change::Decision { Id, Status } => format!(
                    "{} · {} · {}",
                    Locale.T(M::Decision),
                    Id,
                    Locale.State(&Status)
                ),
            });
        }
        self.Dirty = true;
        Ok(Notice)
    }
    /// Rebuilds the transcript from the snapshot the boundary admitted.
    pub fn Rebuild(
        &mut self,
        Locale: &Locale,
        Tools: &ToolCatalog,
        Details: bool,
        Web: Option<&str>,
        Colours: &BTreeMap<String, [u8; 3]>,
    ) -> Result<()> {
        if !self.Dirty {
            return Ok(());
        }
        self.Dirty = false;
        let mut Text = Text::default();
        let mut UserRows = std::collections::BTreeSet::new();
        {
            let Snapshot = self.State.Snapshot();
            let Work = ToolWork::Of(Snapshot, Locale, Tools, Details);
            // The replying persona, in its Recipe's colour.
            let Recipe = crate::Wire::Text(&Snapshot["Session"]["Recipe"], "Id")?;
            let Speaker = match super::Workbench::ByRecipe(Colours, Recipe) {
                Some(Colour) => Shown(format!("◆ {Recipe}"), Role::Colour(*Colour)),
                None => Shown(Recipe, Role::Strong),
            };
            let mut Last = None;
            let mut Made = Made::Of(Snapshot, Web);
            for Message in Snapshot["Messages"].as_array().into_iter().flatten() {
                let Role = Message["Role"].as_str();
                let Source = crate::Inputs::SourceLabel(&Message["Source"]);
                let Person = Role == Some("User") && Source.is_none();
                let Given = Person || Source.is_some();
                if Given {
                    Made.Show(&mut Text);
                    if Last.is_some() {
                        Text.Blank();
                    }
                    Last = Some(Part::Given);
                } else {
                    Made.Add(Message);
                }
                if let Some(Label) = Source {
                    Text.Row(vec![Shown(Locale.T(Label), Role::Dim)]);
                }
                let Start = Text.Rows.len();
                // Reasoning stands before the reply it led to.
                let (Reasoning, Reply): (Vec<&Value>, Vec<&Value>) = Message["Blocks"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .partition(|Block| Block["Kind"] == "Reasoning");
                for Block in Reasoning.into_iter().chain(Reply) {
                    if !Given && Block["Kind"] == "Artifact" {
                        continue;
                    }
                    let mut Rows = Text::default();
                    if Given && Block["Kind"] == "Artifact" {
                        ToolPresentation::Attachment(&mut Rows, &Block["Artifact"], Locale);
                    } else if Role == Some("Assistant") && Block["Kind"] == "Text" {
                        crate::Terminal::Markdown::Render(&mut Rows, OptionalText(Block, "Text"));
                    } else {
                        BlockRows(&mut Rows, Block, Locale, &Work, Details)?;
                    }
                    if Rows.Rows.is_empty() {
                        continue;
                    }
                    if !Given {
                        let Part = match Block["Kind"].as_str() {
                            Some("ToolCall" | "ToolResult" | "NativeTool") => Part::Work,
                            _ => Part::Reply,
                        };
                        match Last {
                            None => {
                                Text.Row(vec![Speaker.clone()]);
                            }
                            Some(Part::Given) => {
                                Text.Blank();
                                Text.Row(vec![Speaker.clone()]);
                            }
                            // The calls of one answer stand together.
                            Some(Part::Work) if Part == Part::Work => {}
                            Some(_) => {
                                Text.Blank();
                            }
                        }
                        Last = Some(Part);
                    }
                    Text.Append(Rows);
                }
                if Person {
                    UserRows.extend(Start..Text.Rows.len());
                }
            }
            // A turn that is still answering shows what it made under the answer.
            if self
                .State
                .Partial()
                .values()
                .all(|(Body, _)| Body.is_empty())
            {
                Made.Show(&mut Text);
            }
            if Last.is_some() {
                Text.Blank();
            }
            for Progress in self.ResearchProgress.values() {
                Paragraph(&mut Text, Progress, Role::Dim);
            }
            // Context changes that affect the conversation: compaction and a context that no longer fits.
            for Context in [
                crate::Context::Compaction(&Snapshot["Compaction"], Locale)?,
                crate::Context::Automatic(&Snapshot["AutomaticCompaction"], Locale)?,
                (Snapshot["ContextMeasurement"]["Fits"] == false)
                    .then(|| Locale.T(M::ContextBlocked)),
            ]
            .into_iter()
            .flatten()
            {
                let Folded: Vec<&str> = Context.lines().take(2).collect();
                let Context = if Details {
                    Context.clone()
                } else {
                    Folded.join("\n")
                };
                Paragraph(&mut Text, &Context, Role::Dim);
            }
            for (Body, PartialReasoning) in self.State.Partial().values() {
                if Body.is_empty() && (!Details || PartialReasoning.is_empty()) {
                    continue;
                }
                if matches!(Last, None | Some(Part::Given)) {
                    Text.Row(vec![Speaker.clone()]);
                }
                if Details && !PartialReasoning.is_empty() {
                    Text.Row(vec![Shown(Locale.T(M::Reasoning), Role::Dim)]);
                    Paragraph(&mut Text, PartialReasoning, Role::Dim);
                }
                crate::Terminal::Markdown::Render(&mut Text, Body);
            }
            Made.Show(&mut Text);
        }
        self.Transcript.SetTranscript(Text, UserRows);
        Ok(())
    }
}
/// What the last rows of a transcript belong to: something given to the
/// Agent, its reply, or its tool work.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Given,
    Reply,
    Work,
}
/// The rows of one message block; a block without rows is not shown.
fn BlockRows(
    Text: &mut Text,
    Block: &Value,
    Locale: &Locale,
    Work: &ToolWork,
    Details: bool,
) -> Result<()> {
    // The schema requires a block's kind and leaves its text optional.
    match crate::Wire::Text(Block, "Kind")? {
        "Text" => Paragraph(Text, OptionalText(Block, "Text"), Role::Plain),
        "Reasoning" if Details => {
            Text.Row(vec![Shown(Locale.T(M::Reasoning), Role::Dim)]);
            Paragraph(Text, OptionalText(Block, "Text"), Role::Dim);
        }
        "Reasoning" => {}
        "ToolCall" => Work.Call(Text, &Block["ToolCall"])?,
        "ToolResult" => Work.Result(Text, &Block["ToolResult"])?,
        "NativeTool" => ToolPresentation::Native(Text, &Block["NativeTool"], Locale, Details),
        _ => ToolPresentation::Artifact(Text, &Block["Artifact"]),
    }
    Ok(())
}
