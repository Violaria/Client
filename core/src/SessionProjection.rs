//! Semantic state of one Host Session, materialized from a validated snapshot and its events.
use crate::{
    Transport::{Failure, Projection, Result, ValidateSnapshot},
    Wire::Text,
};
use ArmillaryProtocol::{Event, ValidateDocument};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub fn IsTerminalRun(State: &str) -> bool {
    matches!(
        State,
        "Completed" | "Failed" | "Cancelled" | "Interrupted" | "ReconcileRequired"
    )
}
pub struct SessionState {
    Position: Projection,
    Snapshot: Value,
    Partial: BTreeMap<String, (String, String)>,
}
impl SessionState {
    pub fn FromSnapshot(Snapshot: Value, Session: &str) -> Result<(Self, u64)> {
        let Cursor = ValidateSnapshot(&Snapshot, Session)?;
        Ok((
            Self {
                Position: Projection {
                    Session: Session.into(),
                    Cursor,
                },
                Snapshot: Snapshot,
                Partial: BTreeMap::new(),
            },
            Cursor,
        ))
    }
    pub fn Snapshot(&self) -> &Value {
        &self.Snapshot
    }
    pub fn Partial(&self) -> &BTreeMap<String, (String, String)> {
        &self.Partial
    }
    pub fn SessionId(&self) -> &str {
        self.Snapshot["Session"]["Id"]
            .as_str()
            .expect("Validated snapshot")
    }
    pub fn ReplaceSnapshot(&mut self, Snapshot: Value) -> Result<()> {
        let (Next, _) = Self::FromSnapshot(Snapshot, self.SessionId())?;
        *self = Next;
        Ok(())
    }
    /// Returns false on replay. A gap or invalid event leaves the cursor at its previous value.
    pub fn ApplyEvent(&mut self, Event: Event) -> Result<bool> {
        let Some(Next) = self.Position.NextCursor(&Event)? else {
            return Ok(false);
        };
        let Snapshot = &mut self.Snapshot;
        let Run = Event.RunId.as_deref().unwrap_or("");
        let Payload = Event.Payload;
        match Event.Type.as_str() {
            "Model.Text" | "Model.Reasoning" => {
                let Delta = Text(&Payload, "Text")?;
                let Partial = self.Partial.entry(Run.to_owned()).or_default();
                if Event.Type == "Model.Text" {
                    Partial.0.push_str(Delta);
                } else {
                    Partial.1.push_str(Delta);
                }
            }
            "Extension.SourceMemory.Loaded" => {
                ValidateDocument("SourceMemoryContext", &Payload)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                if Payload["SessionId"] != Snapshot["Session"]["Id"]
                    || Event.RunId.as_deref() != Payload["RunId"].as_str()
                    || Payload.get("Execution").is_some()
                {
                    return Err(Failure::New(
                        "Protocol.Identity",
                        "Source selection belongs to another Session or Run",
                    ));
                }
                Snapshot["SourceMemoryContext"] = Payload;
            }
            "Extension.Memory.Loaded" => {
                ValidateDocument("MemoryContext", &Payload)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                if Payload["SessionId"] != Snapshot["Session"]["Id"]
                    || Event.RunId.as_deref() != Payload["RunId"].as_str()
                {
                    return Err(Failure::New(
                        "Protocol.Identity",
                        "Memory context belongs to another Session or Run",
                    ));
                }
                Snapshot["MemoryContext"] = Payload;
            }
            "Extension.Compaction.Committed" => {
                ValidateDocument("ContextCompaction", &Payload)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                if Payload["SessionId"] != Snapshot["Session"]["Id"] {
                    return Err(Failure::New(
                        "Protocol.Identity",
                        "Compaction belongs to another Session",
                    ));
                }
                Snapshot["Compaction"] = Payload;
            }
            "Extension.Compaction.Automatic" => {
                ValidateDocument("AutomaticCompactionState", &Payload)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                if Payload["LastAttempt"]["SessionId"] != Snapshot["Session"]["Id"] {
                    return Err(Failure::New(
                        "Protocol.Identity",
                        "Automatic attempt belongs to another Session",
                    ));
                }
                Snapshot["AutomaticCompaction"] = Payload;
            }
            "Extension.Context.Measured" => {
                ValidateDocument("ContextMeasurement", &Payload)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                Snapshot["ContextMeasurement"] = Payload;
            }
            "Message.Committed" => {
                ValidateDocument("Message", &Payload)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                let Messages = Snapshot["Messages"]
                    .as_array_mut()
                    .expect("Validated messages");
                if !Messages
                    .iter()
                    .any(|Message| Message["Id"] == Payload["Id"])
                {
                    Messages.push(Payload.clone());
                }
                if Payload["Role"] == "Assistant" {
                    self.Partial.remove(Run);
                }
            }
            "Run.Accepted" => {
                if Payload["RunId"].as_str() != Event.RunId.as_deref() {
                    return Err(Failure::New("Protocol.Identity", "Run identity mismatch"));
                }
                let Runs = Snapshot["Runs"].as_array_mut().expect("Runs");
                if !Runs.iter().any(|Run| Run["Id"] == Payload["RunId"]) {
                    Runs.push(json!({"Id":Payload["RunId"],"State":Payload["State"]}));
                }
            }
            "Run.State" => {
                let State = Text(&Payload, "State")?;
                if let Some(View) = Snapshot["Runs"]
                    .as_array_mut()
                    .expect("Runs")
                    .iter_mut()
                    .find(|View| Event.RunId.as_deref().is_some_and(|Id| View["Id"] == Id))
                {
                    View["State"] = json!(State);
                    if IsTerminalRun(State) {
                        self.Partial.remove(Run);
                    }
                }
            }
            "Extension.Job.State" => {
                ValidateDocument("JobSummary", &Payload)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                if Payload["SessionId"] != Snapshot["Session"]["Id"] {
                    return Err(Failure::New(
                        "Protocol.Identity",
                        "Job belongs to another Session",
                    ));
                }
                if !Snapshot["Jobs"].is_array() {
                    Snapshot["Jobs"] = json!([]);
                }
                let Jobs = Snapshot["Jobs"].as_array_mut().expect("Jobs");
                if let Some(Job) = Jobs.iter_mut().find(|Job| Job["Id"] == Payload["Id"]) {
                    *Job = Payload;
                } else {
                    Jobs.insert(0, Payload);
                    Jobs.truncate(100);
                }
            }
            "Session.State" => Snapshot["Session"]["State"] = Payload["State"].clone(),
            "Session.Settings" => {
                ValidateDocument("SessionSettings", &Payload)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                Snapshot["Settings"] = Payload;
            }
            "Session.ApprovalMode" => {
                ValidateDocument("SessionApprovalMode", &Payload)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                Snapshot["Session"]["ApprovalMode"] = Payload;
            }
            "Approval.Requested" => {
                ValidateDocument("ApprovalView", &Payload)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                Snapshot["Approvals"]
                    .as_array_mut()
                    .expect("Approvals")
                    .push(Payload);
            }
            "Approval.Decided" => {
                if let Some(Approval) = Snapshot["Approvals"]
                    .as_array_mut()
                    .expect("Approvals")
                    .iter_mut()
                    .find(|Approval| Approval["Id"] == Payload["Id"])
                {
                    *Approval = Payload;
                }
            }
            _ => {}
        }
        self.Position.Cursor = Next;
        Snapshot["Cursor"] = json!(Event.Sequence);
        Snapshot["Session"]["Cursor"] = Snapshot["Cursor"].clone();
        Ok(true)
    }
}
