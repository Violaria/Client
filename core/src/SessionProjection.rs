//! Semantic state of one Host Session, materialized from a validated snapshot and its events.
use crate::{
    Transport::{Failure, Projection, Result, ValidateSnapshot},
    Wire::{Decode, Text},
};
use ArmillaryProtocol::{
    ApprovalView, Event, JobSummary, Message, RunState, SessionInputList, SessionSettings,
    SessionView, ToolCall, ToolResult, ValidateDocument,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::sync::OnceLock;

pub fn IsTerminalRun(State: &str) -> bool {
    matches!(
        State,
        "Completed" | "Failed" | "Cancelled" | "Interrupted" | "ReconcileRequired"
    )
}
/// Run.Accepted precedes a complete RunView. Keep any snapshot fields until the next reload.
#[derive(Serialize, Deserialize)]
pub struct Run {
    pub Id: String,
    pub State: RunState,
    #[serde(flatten)]
    pub Details: Map<String, Value>,
}
impl Run {
    pub fn Active(&self) -> bool {
        matches!(
            self.State,
            RunState::Queued | RunState::Running | RunState::AwaitingPermission
        )
    }
}

#[derive(Serialize, Deserialize)]
pub struct SessionModel {
    pub Session: SessionView,
    pub Cursor: String,
    pub Runs: Vec<Run>,
    pub Messages: Vec<Message>,
    pub Approvals: Vec<ApprovalView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub Jobs: Option<Vec<JobSummary>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub Settings: Option<SessionSettings>,
    #[serde(flatten)]
    pub Extensions: Map<String, Value>,
    /// The queue has its own endpoint. A delta without the request body invalidates this page.
    #[serde(skip)]
    pub Inputs: Option<SessionInputList>,
    /// Calls in progress since the last snapshot, keyed by Run and Call.
    #[serde(skip)]
    pub Tools: BTreeMap<(String, String), ToolCall>,
}
impl SessionModel {
    pub fn Pending(&self) -> impl Iterator<Item = &ApprovalView> {
        self.Approvals
            .iter()
            .filter(|Item| Item.Status == "Pending")
    }
    pub fn ActiveRun(&self) -> Option<&Run> {
        self.Runs.iter().find(|Run| Run.Active())
    }
    /// Whether the work since the person's last message uses a phone or a
    /// computer's screen.
    pub fn OperatesDevice(&self) -> bool {
        UsesDevice(&self.Messages) || self.Tools.values().any(|Call| DeviceTool(&Call.Name))
    }
}
fn DeviceTool(Name: &str) -> bool {
    Name.starts_with("Phone") || Name.starts_with("Screen")
}
fn UsesDevice(Messages: &[Message]) -> bool {
    Messages
        .iter()
        .rev()
        .take_while(|Message| {
            Message.Role != "User"
                || Message
                    .Blocks
                    .iter()
                    .any(|Block| Block.ToolResult.is_some())
        })
        .flat_map(|Message| &Message.Blocks)
        .any(|Block| {
            Block
                .ToolCall
                .as_ref()
                .is_some_and(|Call| DeviceTool(&Call.Name))
        })
}
pub struct SessionState {
    Position: Projection,
    Model: SessionModel,
    Rendering: OnceLock<Value>,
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
                Model: Decode(&Snapshot)?,
                Rendering: OnceLock::new(),
                Partial: BTreeMap::new(),
            },
            Cursor,
        ))
    }
    pub fn Snapshot(&self) -> &Value {
        self.Rendering
            .get_or_init(|| serde_json::to_value(&self.Model).expect("Serializable session"))
    }
    pub fn Model(&self) -> &SessionModel {
        &self.Model
    }
    pub fn Cursor(&self) -> u64 {
        self.Position.Cursor
    }
    pub fn Partial(&self) -> &BTreeMap<String, (String, String)> {
        &self.Partial
    }
    pub fn SessionId(&self) -> &str {
        &self.Model.Session.Id
    }
    pub fn ReplaceInputs(&mut self, Value: &Value) -> Result<()> {
        crate::ResponseIdentity::ValidateInputResponse(
            "SessionInputList",
            Value,
            self.SessionId(),
            None,
        )?;
        self.Model.Inputs = Some(Decode(Value)?);
        Ok(())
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
        let Model = &mut self.Model;
        let Run = Event.RunId.as_ref().map_or("", String::as_str);
        let Payload = Event.Payload;
        match Event.Type.as_str() {
            "Extension.Input.Accepted" | "Extension.Input.State" | "Extension.Input.Blocked" => {
                Model.Inputs = None
            }
            "Tool.Intent" => {
                let Call: ToolCall = Decode(&Payload["Call"])?;
                if Event.CallId.as_ref().is_some_and(|Id| Id != &Call.Id) {
                    return Err(Failure::New(
                        "Protocol.Identity",
                        "Tool intent identity mismatch",
                    ));
                }
                Model.Tools.insert((Run.to_owned(), Call.Id.clone()), Call);
            }
            "Tool.Result" => {
                let Outcome: ToolResult = Decode(&Payload)?;
                if Event
                    .CallId
                    .as_ref()
                    .is_some_and(|Id| Id != &Outcome.CallId)
                {
                    return Err(Failure::New(
                        "Protocol.Identity",
                        "Tool result identity mismatch",
                    ));
                }
                Model.Tools.remove(&(Run.to_owned(), Outcome.CallId));
            }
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
                if Payload["SessionId"] != Model.Session.Id
                    || Event.RunId.as_deref() != Payload["RunId"].as_str()
                    || Payload.get("Execution").is_some()
                {
                    return Err(Failure::New(
                        "Protocol.Identity",
                        "Source selection belongs to another Session or Run",
                    ));
                }
                Model
                    .Extensions
                    .insert("SourceMemoryContext".into(), Payload);
            }
            "Extension.Compaction.Committed" => {
                ValidateDocument("ContextCompaction", &Payload)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                if Payload["SessionId"] != Model.Session.Id {
                    return Err(Failure::New(
                        "Protocol.Identity",
                        "Compaction belongs to another Session",
                    ));
                }
                Model.Extensions.insert("Compaction".into(), Payload);
            }
            "Extension.Compaction.Automatic" => {
                ValidateDocument("AutomaticCompactionState", &Payload)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                if Payload["LastAttempt"]["SessionId"] != Model.Session.Id {
                    return Err(Failure::New(
                        "Protocol.Identity",
                        "Automatic attempt belongs to another Session",
                    ));
                }
                Model
                    .Extensions
                    .insert("AutomaticCompaction".into(), Payload);
            }
            "Extension.Context.Measured" => {
                ValidateDocument("ContextMeasurement", &Payload)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                Model
                    .Extensions
                    .insert("ContextMeasurement".into(), Payload);
            }
            "Message.Committed" => {
                ValidateDocument("Message", &Payload)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                let Message: Message = Decode(&Payload)?;
                if Message.Role == "Assistant" {
                    self.Partial.remove(Run);
                }
                if !Model.Messages.iter().any(|Old| Old.Id == Message.Id) {
                    Model.Messages.push(Message);
                }
            }
            "Run.Accepted" => {
                let Id = Text(&Payload, "RunId")?;
                if Some(Id) != Event.RunId.as_deref() {
                    return Err(Failure::New("Protocol.Identity", "Run identity mismatch"));
                }
                let State = Decode(&Payload["State"])?;
                if !Model.Runs.iter().any(|Run| Run.Id == Id) {
                    Model.Runs.push(Run {
                        Id: Id.into(),
                        State,
                        Details: Map::new(),
                    });
                }
            }
            "Run.State" => {
                let State = Decode(&Payload["State"])?;
                if let Some(View) = Model.Runs.iter_mut().find(|View| View.Id == Run) {
                    View.State = State;
                    if !View.Active() {
                        Model.Tools.retain(|(Owner, _), _| Owner != Run);
                        self.Partial.remove(Run);
                    }
                }
            }
            "Extension.Job.State" => {
                ValidateDocument("JobSummary", &Payload)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                if Payload["SessionId"] != Model.Session.Id {
                    return Err(Failure::New(
                        "Protocol.Identity",
                        "Job belongs to another Session",
                    ));
                }
                let Summary: JobSummary = Decode(&Payload)?;
                let Jobs = Model.Jobs.get_or_insert_with(Vec::new);
                if let Some(Job) = Jobs.iter_mut().find(|Job| Job.Id == Summary.Id) {
                    *Job = Summary;
                } else {
                    Jobs.insert(0, Summary);
                    Jobs.truncate(100);
                }
            }
            "Session.State" => Model.Session.State = Decode(&Payload["State"])?,
            "Session.Settings" => {
                ValidateDocument("SessionSettings", &Payload)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                Model.Settings = Some(Decode(&Payload)?);
            }
            "Session.ApprovalMode" => {
                ValidateDocument("SessionApprovalMode", &Payload)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                Model.Session.ApprovalMode = Some(Decode(&Payload)?);
            }
            "Approval.Requested" | "Approval.Decided" => {
                ValidateDocument("ApprovalView", &Payload)
                    .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
                let View: ApprovalView = Decode(&Payload)?;
                if View.SessionId != Model.Session.Id
                    || Event.RunId.as_ref().is_some_and(|Run| Run != &View.RunId)
                {
                    return Err(Failure::New(
                        "Protocol.Identity",
                        "Approval belongs to another Session or Run",
                    ));
                }
                if let Some(Old) = Model.Approvals.iter_mut().find(|Old| Old.Id == View.Id) {
                    if Old.RunId != View.RunId || Old.Call.Id != View.Call.Id {
                        return Err(Failure::New(
                            "Protocol.Identity",
                            "Approval changed call or Run",
                        ));
                    }
                    *Old = View;
                } else {
                    Model.Approvals.push(View);
                }
            }
            _ => {}
        }
        self.Position.Cursor = Next;
        Model.Session.Cursor = Event.Sequence.clone();
        Model.Cursor = Event.Sequence;
        if matches!(Event.Type.as_str(), "Model.Text" | "Model.Reasoning") {
            if let Some(Cache) = self.Rendering.get_mut() {
                Cache["Cursor"] = Value::String(Model.Cursor.clone());
                Cache["Session"]["Cursor"] = Value::String(Model.Cursor.clone());
            }
        } else {
            self.Rendering.take();
        }
        Ok(true)
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn WorkOnADeviceIsToldByItsCallsSinceTheLastMessage() {
        let Said = json!({"Id":"1","Role":"User","Blocks":[{"Kind":"Text","Text":"go"}]});
        let Call = |Name: &str| {
            json!({"Id":"2","Role":"Assistant","Blocks":[
                {"Kind":"ToolCall","ToolCall":{"Id":"c","Name":Name,"Arguments":{}}}]})
        };
        let Uses =
            |Messages: Value| UsesDevice(&serde_json::from_value::<Vec<_>>(Messages).unwrap());
        assert!(Uses(json!([Said, Call("ScreenOperate")])));
        assert!(Uses(json!([Said, Call("PhoneObserve")])));
        assert!(!Uses(json!([Said, Call("Bash")])));
        assert!(!Uses(json!([Said, Call("ScreenOperate"), Said])));
    }
}
