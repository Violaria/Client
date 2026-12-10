//! Semantic state of one Host Session, materialized from a validated snapshot and its events.
use crate::{
    Transport::{Failure, Projection, Result, validateSnapshot},
    Wire::text,
};
use ArmillaryProtocol::{Event, ValidateDocument};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub fn IsTerminalRun(state: &str) -> bool {
    matches!(
        state,
        "completed" | "failed" | "cancelled" | "interrupted" | "reconcileRequired"
    )
}
pub struct SessionState {
    Position: Projection,
    Snapshot: Value,
    Partial: BTreeMap<String, (String, String)>,
}
impl SessionState {
    pub fn FromSnapshot(snapshot: Value, session: &str) -> Result<(Self, u64)> {
        let cursor = validateSnapshot(&snapshot, session)?;
        Ok((
            Self {
                Position: Projection {
                    session: session.into(),
                    cursor,
                },
                Snapshot: snapshot,
                Partial: BTreeMap::new(),
            },
            cursor,
        ))
    }
    pub fn Snapshot(&self) -> &Value {
        &self.Snapshot
    }
    pub fn Partial(&self) -> &BTreeMap<String, (String, String)> {
        &self.Partial
    }
    pub fn SessionId(&self) -> &str {
        self.Snapshot["session"]["id"]
            .as_str()
            .expect("Validated snapshot")
    }
    pub fn ReplaceSnapshot(&mut self, snapshot: Value) -> Result<()> {
        let (next, _) = Self::FromSnapshot(snapshot, self.SessionId())?;
        *self = next;
        Ok(())
    }
    /// Returns false on replay. A gap or invalid event leaves the cursor at its previous value.
    pub fn ApplyEvent(&mut self, event: Event) -> Result<bool> {
        let Some(Next) = self.Position.NextCursor(&event)? else {
            return Ok(false);
        };
        let snapshot = &mut self.Snapshot;
        let run = event.runId.as_deref().unwrap_or("");
        let payload = event.payload;
        match event.r#type.as_str() {
            "model.text" | "model.reasoning" => {
                let delta = text(&payload, "text")?;
                let partial = self.Partial.entry(run.to_owned()).or_default();
                if event.r#type == "model.text" {
                    partial.0.push_str(delta);
                } else {
                    partial.1.push_str(delta);
                }
            }
            "extension.sourceMemory.loaded" => {
                ValidateDocument("SourceMemoryContext", &payload)
                    .map_err(|error| Failure::new("protocol.invalid", error))?;
                if payload["sessionId"] != snapshot["session"]["id"]
                    || event.runId.as_deref() != payload["runId"].as_str()
                    || payload.get("execution").is_some()
                {
                    return Err(Failure::new(
                        "protocol.identity",
                        "Source selection belongs to another Session or Run",
                    ));
                }
                snapshot["sourceMemoryContext"] = payload;
            }
            "extension.memory.loaded" => {
                ValidateDocument("MemoryContext", &payload)
                    .map_err(|error| Failure::new("protocol.invalid", error))?;
                if payload["sessionId"] != snapshot["session"]["id"]
                    || event.runId.as_deref() != payload["runId"].as_str()
                {
                    return Err(Failure::new(
                        "protocol.identity",
                        "Memory context belongs to another Session or Run",
                    ));
                }
                snapshot["memoryContext"] = payload;
            }
            "extension.compaction.committed" => {
                ValidateDocument("ContextCompaction", &payload)
                    .map_err(|error| Failure::new("protocol.invalid", error))?;
                if payload["sessionId"] != snapshot["session"]["id"] {
                    return Err(Failure::new(
                        "protocol.identity",
                        "Compaction belongs to another Session",
                    ));
                }
                snapshot["compaction"] = payload;
            }
            "extension.compaction.automatic" => {
                ValidateDocument("AutomaticCompactionState", &payload)
                    .map_err(|error| Failure::new("protocol.invalid", error))?;
                if payload["lastAttempt"]["sessionId"] != snapshot["session"]["id"] {
                    return Err(Failure::new(
                        "protocol.identity",
                        "Automatic attempt belongs to another Session",
                    ));
                }
                snapshot["automaticCompaction"] = payload;
            }
            "extension.context.measured" => {
                ValidateDocument("ContextMeasurement", &payload)
                    .map_err(|error| Failure::new("protocol.invalid", error))?;
                snapshot["contextMeasurement"] = payload;
            }
            "message.committed" => {
                ValidateDocument("Message", &payload)
                    .map_err(|error| Failure::new("protocol.invalid", error))?;
                let messages = snapshot["messages"]
                    .as_array_mut()
                    .expect("Validated messages");
                if !messages
                    .iter()
                    .any(|message| message["id"] == payload["id"])
                {
                    messages.push(payload.clone());
                }
                if payload["role"] == "assistant" {
                    self.Partial.remove(run);
                }
            }
            "run.accepted" => {
                if payload["runId"].as_str() != event.runId.as_deref() {
                    return Err(Failure::new("protocol.identity", "Run identity mismatch"));
                }
                let runs = snapshot["runs"].as_array_mut().expect("Runs");
                if !runs.iter().any(|run| run["id"] == payload["runId"]) {
                    runs.push(json!({"id":payload["runId"],"state":payload["state"]}));
                }
            }
            "run.state" => {
                let state = text(&payload, "state")?;
                if let Some(view) = snapshot["runs"]
                    .as_array_mut()
                    .expect("Runs")
                    .iter_mut()
                    .find(|view| event.runId.as_deref().is_some_and(|id| view["id"] == id))
                {
                    view["state"] = json!(state);
                    if IsTerminalRun(state) {
                        self.Partial.remove(run);
                    }
                }
            }
            "extension.job.state" => {
                ValidateDocument("JobSummary", &payload)
                    .map_err(|error| Failure::new("protocol.invalid", error))?;
                if payload["sessionId"] != snapshot["session"]["id"] {
                    return Err(Failure::new(
                        "protocol.identity",
                        "Job belongs to another Session",
                    ));
                }
                if !snapshot["jobs"].is_array() {
                    snapshot["jobs"] = json!([]);
                }
                let jobs = snapshot["jobs"].as_array_mut().expect("Jobs");
                if let Some(job) = jobs.iter_mut().find(|job| job["id"] == payload["id"]) {
                    *job = payload;
                } else {
                    jobs.insert(0, payload);
                    jobs.truncate(100);
                }
            }
            "session.state" => snapshot["session"]["state"] = payload["state"].clone(),
            "session.settings" => {
                ValidateDocument("SessionSettings", &payload)
                    .map_err(|error| Failure::new("protocol.invalid", error))?;
                snapshot["settings"] = payload;
            }
            "session.approvalMode" => {
                ValidateDocument("SessionApprovalMode", &payload)
                    .map_err(|error| Failure::new("protocol.invalid", error))?;
                snapshot["session"]["approvalMode"] = payload;
            }
            "approval.requested" => {
                ValidateDocument("ApprovalView", &payload)
                    .map_err(|error| Failure::new("protocol.invalid", error))?;
                snapshot["approvals"]
                    .as_array_mut()
                    .expect("Approvals")
                    .push(payload);
            }
            "approval.decided" => {
                if let Some(approval) = snapshot["approvals"]
                    .as_array_mut()
                    .expect("Approvals")
                    .iter_mut()
                    .find(|approval| approval["id"] == payload["id"])
                {
                    *approval = payload;
                }
            }
            _ => {}
        }
        self.Position.cursor = Next;
        snapshot["cursor"] = json!(event.sequence);
        snapshot["session"]["cursor"] = snapshot["cursor"].clone();
        Ok(true)
    }
}
