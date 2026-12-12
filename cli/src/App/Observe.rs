use super::Observation::{Observer, Update};
use crate::{
    Locale,
    Messages::Message as M,
    Ports::ClientPort,
    Tools::ToolSource,
    Transport::{Failure, Result},
};
use ArmillaryProtocol::{Event, ValidateDocument};
use serde_json::Value;
use std::{
    io::{self, IsTerminal, Write},
    ops::ControlFlow,
};
pub(super) fn Terminal(State: &str) -> bool {
    [
        "Completed",
        "Cancelled",
        "Failed",
        "Interrupted",
        "ReconcileRequired",
    ]
    .contains(&State)
}
pub(super) async fn Watch(
    Client: &ClientPort,
    Locale: &Locale,
    Session: &str,
    After: u64,
    Run: Option<&str>,
    JsonMode: bool,
) -> Result<()> {
    let mut Observer = Observer::New(Client.clone(), Session, After);
    let mut Watch = Watch {
        Locale,
        Session,
        Run,
        JsonMode,
        Recovering: false,
        Tools: ToolSource::New(Client),
    };
    loop {
        match Observer.Next().await? {
            Update::Reconnecting => {
                if !JsonMode {
                    crate::Output::Notice(Locale.T(M::Reconnect));
                }
            }
            Update::Event(Event) => {
                if Watch.HandleEvent(&Event).await?.is_break() {
                    return Ok(());
                }
            }
            Update::Snapshot(Snapshot) => {
                if Watch.HandleSnapshot(&Snapshot).await?.is_break() {
                    return Ok(());
                }
            }
        }
    }
}

/// One foreground watch. Each step returns `Break` when the watch is over.
struct Watch<'a> {
    Locale: &'a Locale,
    Session: &'a str,
    Run: Option<&'a str>,
    JsonMode: bool,
    /// Set by a snapshot: committed messages replace model text deltas until
    /// the next assistant message.
    Recovering: bool,
    Tools: ToolSource<'a>,
}
impl Watch<'_> {
    async fn HandleEvent(&mut self, Event: &Event) -> Result<ControlFlow<()>> {
        if self.JsonMode {
            crate::Output::Line(
                serde_json::to_string(Event)
                    .map_err(|Error| Failure::New("Protocol.Json", Error.to_string()))?,
            );
        } else {
            self.RenderEvent(Event).await?;
        }
        if Event.Type == "Approval.Requested" && self.LeavePending(&Event.Payload) {
            return Ok(ControlFlow::Break(()));
        }
        if Event.Type == "Extension.Agent.Approval.Requested" {
            ValidateDocument("AgentApprovalView", &Event.Payload)
                .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
            let Approval = serde_json::from_value(Event.Payload.clone())
                .map_err(|Error| Failure::New("Protocol.Invalid", Error.to_string()))?;
            crate::Agents::HandleApproval(self.Locale, self.Session, &Approval).await?;
        }
        if Event.Type == "Run.State" && Event.RunId.as_deref() == self.Run {
            return self.SettleRunState(Event);
        }
        Ok(ControlFlow::Continue(()))
    }

    // A one-shot command without a terminal leaves the decision to another client.
    // Session watchers stay attached. Automatically approved calls also emit a request.
    fn LeavePending(&self, Approval: &Value) -> bool {
        self.Run.is_some_and(|Run| Approval["RunId"] == Run)
            && Approval["Status"] == "Pending"
            && !io::stdin().is_terminal()
    }

    /// Text-mode rendering of one event.
    async fn RenderEvent(&mut self, Event: &Event) -> Result<()> {
        let Locale = self.Locale;
        if Event.Type == "Message.Committed"
            && (self.Recovering || Event.Payload.get("Source").is_some())
        {
            PrintMessage(&Event.Payload, Locale, &self.Tools).await?;
            if Event.Payload["Role"] == "Assistant" {
                self.Recovering = false;
            }
        } else if Event.Type == "Model.Text" && !self.Recovering {
            crate::Output::Text(crate::Wire::Text(&Event.Payload, "Text")?);
            io::stdout()
                .flush()
                .map_err(|_| Failure::New("File.Stdout", "Could not write terminal output"))?;
        } else if Event.Type == "Extension.SourceMemory.Loaded" {
            ValidateDocument("SourceMemoryContext", &Event.Payload)
                .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
            if Event.Payload["SessionId"] != Event.SessionId
                || Event.Payload["RunId"].as_str() != Event.RunId.as_deref()
                || Event.Payload.get("Execution").is_some()
            {
                return Err(Failure::New(
                    "Protocol.Identity",
                    "Source selection belongs to another Session or Run",
                ));
            }
            if let Some(Text) = crate::SourceMemory::Context(&Event.Payload, Locale)? {
                crate::Output::Aside(&Text);
            }
        } else if Event.Type == "Extension.Compaction.Committed" {
            if let Some(Summary) = crate::Context::Compaction(&Event.Payload, Locale)? {
                crate::Output::Aside(&Summary);
            }
        } else if Event.Type == "Extension.Agent.Compaction" {
            let Agent = Event.Payload["AgentId"].as_str().ok_or_else(|| {
                Failure::New("Protocol.Invalid", "Agent compaction names no Agent")
            })?;
            crate::Output::Aside(format_args!(
                "\n{}\n{}",
                Locale.T(M::AgentCompacted { Agent }),
                crate::Context::CompactionDetail(&Event.Payload["Compaction"], Locale)?
            ));
        } else if Event.Type == "Extension.Compaction.Automatic" {
            if let Some(Status) = crate::Context::Automatic(&Event.Payload, Locale)? {
                crate::Output::Aside(&Status);
            }
        } else if Event.Type == "Extension.Context.Measured" {
            if let Some(Measurement) = crate::Context::Format(&Event.Payload, Locale)? {
                crate::Output::Aside(format_args!("\n{Measurement}"));
            }
        } else if Event.Type == "Tool.Intent" || Event.Type == "Tool.Result" {
            let Tools = self.Tools.Catalog().await?;
            if let Some(Progress) =
                crate::Research::Progress(&Event.Type, &Event.Payload, Locale, Tools)?
            {
                crate::Output::Aside(format_args!("\n{Progress}"));
            } else if Event.Type == "Tool.Result"
                && let Some(Receipt) = crate::Effects::Receipt(&Event.Payload["Receipt"], Locale)?
            {
                crate::Output::Aside(format_args!("\n{Receipt}"));
            }
        } else if Event.Type == "Approval.Requested" && Event.Payload["Status"] == "Pending" {
            self.AnnounceApproval(&Event.Payload).await?;
        }
        Ok(())
    }

    /// Text-mode description of a pending approval: its scope, its preview
    /// and the tool call it gates. A remote Host is answered with a separate
    /// command, which is printed here.
    async fn AnnounceApproval(&self, Payload: &Value) -> Result<()> {
        let Locale = self.Locale;
        let Approval = crate::Wire::Text(Payload, "Id")?;
        crate::Output::Notice("");
        crate::Output::ShowNotice(&crate::Views::ApprovalPending(Locale, Approval));
        crate::Output::Notice(crate::Effects::WorkflowScope(Payload, Locale)?);
        if let Some(Notice) = crate::Hooks::Notice(Payload, Locale)? {
            crate::Output::Notice(Notice);
        }
        let Suggestions = crate::PermissionRules::Suggestions(Payload, Locale)?;
        if !Suggestions.is_empty() {
            crate::Output::Notice(Locale.T(M::ApprovalRememberHint {
                Rules: &Suggestions.join(" · "),
            }));
        }
        if let Some(Preview) = crate::Effects::Preview(&Payload["Preview"], Locale)? {
            crate::Output::Notice(&Preview);
            crate::Output::Notice(format_args!(
                "armillary approval decide {Approval} approve --digest {}",
                crate::Wire::Text(&Payload["Preview"], "Digest")?
            ));
        }
        if Payload.get("Preview").is_none() {
            crate::Output::Notice(Locale.T(M::ApprovalInstruction { Approval }));
        }
        let Name = crate::Wire::Text(&Payload["Call"], "Name")?;
        let Label = self.Tools.Catalog().await?.Label(Name, Locale);
        crate::Output::Notice(format_args!(
            "{} · {}\n{}",
            Label,
            Locale.T(M::ToolArguments),
            serde_json::to_string_pretty(&Payload["Call"]["Arguments"])
                .map_err(|Error| Failure::New("Protocol.Json", Error.to_string()))?
        ));
        Ok(())
    }

    fn SettleRunState(&mut self, Event: &Event) -> Result<ControlFlow<()>> {
        let State = crate::Wire::Text(&Event.Payload, "State")?;
        if Terminal(State) {
            if !self.JsonMode {
                crate::Output::Notice("");
                crate::Output::ShowNotice(&crate::Views::RunEnded(
                    self.Locale,
                    crate::Wire::Text(&Event.Payload, "RunId")?,
                    State,
                ));
            }
            if State != "Completed" {
                return Err(Failure::New("Run.Incomplete", State));
            }
            return Ok(ControlFlow::Break(()));
        }
        Ok(ControlFlow::Continue(()))
    }

    async fn HandleSnapshot(&mut self, Snapshot: &Value) -> Result<ControlFlow<()>> {
        if self.JsonMode {
            crate::Output::Line(serde_json::json!({"Type":"Client.Snapshot","Snapshot":Snapshot}));
        } else {
            self.RenderSnapshot(Snapshot).await?;
            self.Recovering = true;
        }
        if let Some(Pending) = Snapshot["Approvals"]
            .as_array()
            .and_then(|Items| Items.iter().find(|Item| self.LeavePending(Item)))
        {
            if !self.JsonMode {
                self.AnnounceApproval(Pending).await?;
            }
            return Ok(ControlFlow::Break(()));
        }
        if let Some(Run) = self.Run
            && let Some(View) = Snapshot["Runs"]
                .as_array()
                .and_then(|Runs| Runs.iter().find(|Candidate| Candidate["Id"] == Run))
            && let Some(State) = View["State"].as_str()
            && Terminal(State)
        {
            if State != "Completed" {
                return Err(Failure::New("Run.Incomplete", State));
            }
            return Ok(ControlFlow::Break(()));
        }
        Ok(ControlFlow::Continue(()))
    }

    /// Text-mode rendering of a resynchronization snapshot.
    async fn RenderSnapshot(&self, Snapshot: &Value) -> Result<()> {
        let Locale = self.Locale;
        crate::Output::Notice(format_args!("\n{}", Locale.T(M::Resynchronized)));
        if let Some(Text) = crate::SourceMemory::Context(&Snapshot["SourceMemoryContext"], Locale)?
        {
            crate::Output::Aside(&Text);
        }
        if let Some(Status) = crate::Context::Automatic(&Snapshot["AutomaticCompaction"], Locale)? {
            crate::Output::Aside(&Status);
        }
        if let Some(Summary) = crate::Context::Compaction(&Snapshot["Compaction"], Locale)? {
            crate::Output::Aside(&Summary);
        }
        if let Some(Measurement) = crate::Context::Format(&Snapshot["ContextMeasurement"], Locale)?
        {
            crate::Output::Aside(&Measurement);
        }
        for Message in Snapshot["Messages"].as_array().into_iter().flatten() {
            PrintMessage(Message, Locale, &self.Tools).await?;
        }
        Ok(())
    }
}

async fn PrintMessage(Message: &Value, Locale: &Locale, Tools: &ToolSource<'_>) -> Result<()> {
    for Block in Message["Blocks"].as_array().into_iter().flatten() {
        let Some(Result) = Block.get("ToolResult") else {
            continue;
        };
        if let Some(Progress) =
            crate::Research::Progress("Tool.Result", Result, Locale, Tools.Catalog().await?)?
        {
            crate::Output::Notice(&Progress);
        } else if let Some(Receipt) = crate::Effects::Receipt(&Result["Receipt"], Locale)? {
            crate::Output::Line(&Receipt);
        }
    }
    if let Some(Label) = crate::Inputs::SourceLabel(&Message["Source"]) {
        crate::Output::Line(Locale.T(Label));
    }
    if Message["Role"] == "Assistant" || Message.get("Source").is_some() {
        for Block in Message["Blocks"].as_array().into_iter().flatten() {
            if Block["Kind"] == "Text"
                && let Some(Text) = Block["Text"].as_str()
            {
                crate::Output::Line(Text);
            }
        }
    }
    Ok(())
}
