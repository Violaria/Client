use super::*;
use crate::{
    Present::{Role, Text},
    Terminal::{
        Style::{paragraph, shown},
        ToolPresentation::{self, Made, ToolWork},
    },
    Wire::{optionalText, text},
};
/// The key of text that belongs to no Run: the Protocol leaves `Event.runId` optional.
const NO_RUN: &str = "";
impl App {
    pub(super) fn setSnapshot(&mut self, snapshot: Value) -> Result<()> {
        let id = snapshot["session"]["id"]
            .as_str()
            .ok_or_else(|| Failure::new("protocol.invalid", "Missing session"))?
            .to_string();
        self.select(&id, Some(snapshot))
    }
    /// Selects a Session: its draft, its pending work and the pane showing
    /// it. A fresh snapshot replaces the one followed.
    pub(super) fn select(&mut self, id: &str, snapshot: Option<Value>) -> Result<()> {
        if let Some(snapshot) = snapshot {
            validateSnapshot(&snapshot, id)?;
            self.admit(snapshot, id)?;
        }
        if self.session.as_deref() != Some(id) {
            self.selectionEpoch = self.selectionEpoch.wrapping_add(1);
            self.selecting = false;
            self.persist()?;
            let (store, mut draft) = DraftStore::open(&self.directory, &self.scope, id)?;
            if self.session.is_none() {
                self.store.transfer(&mut self.draft, &store, &mut draft)?;
            }
            self.store = store;
            self.editor = Editor::new(draft.Text.clone());
            self.draft = draft;
            self.historyIndex = None;
            self.scroll = 0;
            self.cronView = None;
            self.agentView = None;
            self.candidateView = None;
            self.candidateQuery = None;
            self.candidateEpoch = self.candidateEpoch.wrapping_add(1);
            self.agentQuery = None;
            self.cronHistory = false;
            self.inputList = None;
            self.taskList.clear();
            self.taskDetail = None;
            self.taskId = None;
            self.taskOutput = JobOutput::default();
        }
        self.session = Some(id.into());
        self.pending = Submission::open(&stateDirectory()?, &self.scope, id)?
            .pending()?
            .is_some()
            || self.inputPending(id)?
            || self.cronPending(id)?
            || self.agentPending(id)?
            || self.candidatePending(id)?;
        if self.viewing() != Some(id) {
            self.workbench
                .reveal(crate::Workbench::View::Session { session: id.into() });
        }
        self.workbenchChanged()
    }
    /// Rebuilds the transcript of each followed Session that changed.
    pub(in crate::Terminal) fn rebuild(&mut self) -> Result<()> {
        for follower in self.followers.values_mut() {
            if let Some(projection) = &mut follower.projection {
                projection.rebuild(&self.locale, &self.tools, self.details, self.web.as_deref())?;
            }
        }
        Ok(())
    }
}
/// One Session as a pane shows it: the snapshot the boundary admitted, the
/// events applied to it since, and the transcript drawn from both.
pub(crate) struct SessionProjection {
    pub State: ArmillaryClient::SessionProjection::SessionState,
    researchProgress: BTreeMap<String, String>,
    dirty: bool,
    pub transcript: Document,
}
impl SessionProjection {
    /// A projection of the snapshot of `session`; returns it with the cursor
    /// to observe after.
    pub fn new(snapshot: Value, session: &str) -> Result<(Self, u64)> {
        let (state, cursor) = ArmillaryClient::SessionProjection::SessionState::FromSnapshot(snapshot, session)?;
        Ok((
            Self {
                State: state,
                researchProgress: BTreeMap::new(),
                dirty: true,
                transcript: Document::default(),
            },
            cursor,
        ))
    }
    pub fn invalidate(&mut self) {
        self.dirty = true;
    }
    /// Applies one observed update; returns the notice it gives, if any.
    pub fn apply(
        &mut self,
        update: Update,
        locale: &Locale,
        tools: &ToolCatalog,
    ) -> Result<Option<String>> {
        let mut notice = None;
        match update {
            Update::Reconnecting => notice = Some(locale.t(M::Reconnect)),
            Update::Snapshot(value) => {
                self.State.ReplaceSnapshot(value)?;
                self.researchProgress.clear();
                notice = Some(locale.t(M::Resynchronized));
            }
            Update::Event(event) => {
                let payload = &event.payload;
                let run = event.runId.as_deref().unwrap_or(NO_RUN);
                if let Some(progress) =
                    crate::Research::progress(&event.r#type, payload, locale, tools)?
                {
                    // The notice shows the heading of the progress text.
                    notice = Some(progress.lines().next().unwrap_or_default().into());
                    let call = if event.r#type == "tool.intent" {
                        text(&payload["call"], "id")?
                    } else {
                        text(payload, "callId")?
                    };
                    let key = format!("{run}:{call}");
                    if event.r#type == "tool.intent" {
                        self.researchProgress.insert(key, progress);
                    } else {
                        self.researchProgress.remove(&key);
                    }
                }

                if event.r#type == "run.state" {
                    let state = text(&event.payload, "state")?;
                    if self.State.Snapshot()["runs"]
                        .as_array()
                        .expect("Runs")
                        .iter()
                        .any(|view| event.runId.as_deref().is_some_and(|id| view["id"] == id))
                    {
                        if terminal(state) {
                            let prefix = format!("{run}:");
                            self.researchProgress
                                .retain(|key, _| !key.starts_with(&prefix));
                        }
                        if state == "reconcileRequired" {
                            notice = Some(locale.t(M::RunUnresolved));
                        }
                    }
                }
                self.State.ApplyEvent(event)?;
            }
        }
        self.dirty = true;
        Ok(notice)
    }
    /// Rebuilds the transcript from the snapshot the boundary admitted.
    pub fn rebuild(
        &mut self,
        locale: &Locale,
        tools: &ToolCatalog,
        details: bool,
        web: Option<&str>,
    ) -> Result<()> {
        if !self.dirty {
            return Ok(());
        }
        self.dirty = false;
        let mut text = Text::default();
        let mut userRows = std::collections::BTreeSet::new();
        {
            let snapshot = self.State.Snapshot();
            let work = ToolWork::of(snapshot, locale, tools, details);
            let speaker = shown(
                crate::Wire::text(&snapshot["session"]["recipe"], "id")?,
                Role::Strong,
            );
            let mut last = None;
            let mut made = Made::of(snapshot, web);
            for message in snapshot["messages"].as_array().into_iter().flatten() {
                let role = message["role"].as_str();
                let source = crate::Inputs::sourceLabel(&message["source"]);
                let person = role == Some("user") && source.is_none();
                let given = person || source.is_some();
                if given {
                    made.show(&mut text);
                    if last.is_some() {
                        text.blank();
                    }
                    last = Some(Part::Given);
                } else {
                    made.add(message);
                }
                if let Some(label) = source {
                    text.row(vec![shown(locale.t(label), Role::Dim)]);
                }
                let start = text.rows.len();
                // Reasoning stands before the reply it led to.
                let (reasoning, reply): (Vec<&Value>, Vec<&Value>) = message["blocks"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .partition(|block| block["kind"] == "reasoning");
                for block in reasoning.into_iter().chain(reply) {
                    if !given && block["kind"] == "artifact" {
                        continue;
                    }
                    let mut rows = Text::default();
                    if given && block["kind"] == "artifact" {
                        ToolPresentation::attachment(&mut rows, &block["artifact"], locale);
                    } else if role == Some("assistant") && block["kind"] == "text" {
                        crate::Terminal::Markdown::render(&mut rows, optionalText(block, "text"));
                    } else {
                        blockRows(&mut rows, block, locale, &work, details)?;
                    }
                    if rows.rows.is_empty() {
                        continue;
                    }
                    if !given {
                        let part = match block["kind"].as_str() {
                            Some("toolCall" | "toolResult" | "nativeTool") => Part::Work,
                            _ => Part::Reply,
                        };
                        match last {
                            None => {
                                text.row(vec![speaker.clone()]);
                            }
                            Some(Part::Given) => {
                                text.blank();
                                text.row(vec![speaker.clone()]);
                            }
                            // The calls of one answer stand together.
                            Some(Part::Work) if part == Part::Work => {}
                            Some(_) => {
                                text.blank();
                            }
                        }
                        last = Some(part);
                    }
                    text.append(rows);
                }
                if person {
                    userRows.extend(start..text.rows.len());
                }
            }
            // A turn that is still answering shows what it made under the answer.
            if self.State.Partial().values().all(|(body, _)| body.is_empty()) {
                made.show(&mut text);
            }
            if last.is_some() {
                text.blank();
            }
            for progress in self.researchProgress.values() {
                paragraph(&mut text, progress, Role::Dim);
            }
            // Context changes that affect the conversation: compaction and a context that no longer fits.
            for context in [
                crate::Context::compaction(&snapshot["compaction"], locale)?,
                crate::Context::automatic(&snapshot["automaticCompaction"], locale)?,
                (snapshot["contextMeasurement"]["fits"] == false)
                    .then(|| locale.t(M::ContextBlocked)),
            ]
            .into_iter()
            .flatten()
            {
                let folded: Vec<&str> = context.lines().take(2).collect();
                let context = if details {
                    context.clone()
                } else {
                    folded.join("\n")
                };
                paragraph(&mut text, &context, Role::Dim);
            }
            for (body, partialReasoning) in self.State.Partial().values() {
                if body.is_empty() && (!details || partialReasoning.is_empty()) {
                    continue;
                }
                if matches!(last, None | Some(Part::Given)) {
                    text.row(vec![speaker.clone()]);
                }
                if details && !partialReasoning.is_empty() {
                    text.row(vec![shown(locale.t(M::Reasoning), Role::Dim)]);
                    paragraph(&mut text, partialReasoning, Role::Dim);
                }
                crate::Terminal::Markdown::render(&mut text, body);
            }
            made.show(&mut text);
        }
        self.transcript.setTranscript(text, userRows);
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
fn blockRows(
    text: &mut Text,
    block: &Value,
    locale: &Locale,
    work: &ToolWork,
    details: bool,
) -> Result<()> {
    // The schema requires a block's kind and leaves its text optional.
    match crate::Wire::text(block, "kind")? {
        "text" => paragraph(text, optionalText(block, "text"), Role::Plain),
        "reasoning" if details => {
            text.row(vec![shown(locale.t(M::Reasoning), Role::Dim)]);
            paragraph(text, optionalText(block, "text"), Role::Dim);
        }
        "reasoning" => {}
        "toolCall" => work.call(text, &block["toolCall"])?,
        "toolResult" => work.result(text, &block["toolResult"])?,
        "nativeTool" => ToolPresentation::native(text, &block["nativeTool"], locale, details),
        _ => ToolPresentation::artifact(text, &block["artifact"]),
    }
    Ok(())
}
