use super::observation::{Observer, Update};
use crate::{
    Locale,
    messages::Message as M,
    ports::{ClientPort, Command as AppCommand, SessionCommand},
    tools::ToolSource,
    transport::{Failure, Result},
};
use armillaryProtocol::{Event, validate};
use serde_json::Value;
use std::{
    io::{self, IsTerminal, Write},
    ops::ControlFlow,
};
pub(super) fn terminal(state: &str) -> bool {
    [
        "completed",
        "cancelled",
        "failed",
        "interrupted",
        "reconcileRequired",
    ]
    .contains(&state)
}
pub(super) async fn watch(
    client: &ClientPort,
    locale: &Locale,
    session: &str,
    after: u64,
    run: Option<&str>,
    jsonMode: bool,
) -> Result<()> {
    watchMode(client, locale, session, after, run, jsonMode, false).await
}
pub(super) async fn watchCrons(
    client: &ClientPort,
    locale: &Locale,
    session: &str,
    jsonMode: bool,
) -> Result<()> {
    if !jsonMode {
        crate::output::notice(locale.t(M::CronForeground));
    }
    watchMode(client, locale, session, 0, None, jsonMode, true).await
}
async fn watchMode(
    client: &ClientPort,
    locale: &Locale,
    session: &str,
    after: u64,
    run: Option<&str>,
    jsonMode: bool,
    cronMode: bool,
) -> Result<()> {
    let mut observer = Observer::new(client.clone(), session, after);
    let mut watch = Watch {
        client,
        locale,
        session,
        run,
        jsonMode,
        cronMode,
        recovering: false,
        tools: ToolSource::new(client),
    };
    loop {
        let mut settled = false;
        match observer.next().await? {
            Update::Reconnecting => {
                if !jsonMode {
                    crate::output::notice(locale.t(M::Reconnect));
                }
            }
            Update::Event(event) => {
                // Drain model text through its terminal event before consulting a Store
                // that may already be ahead of this observation stream.
                settled = settlesWatch(&event);
                if watch.handleEvent(&event).await?.is_break() {
                    return Ok(());
                }
            }
            Update::Snapshot(snapshot) => {
                settled = true;
                if watch.handleSnapshot(&snapshot).await?.is_break() {
                    return Ok(());
                }
            }
        }
        if watch.cronMode && settled && !crate::crons::foregroundWork(client, session).await? {
            return Ok(());
        }
    }
}

/// Whether an event may have ended the foreground work a cron watch waits on.
fn settlesWatch(event: &Event) -> bool {
    event.r#type == "run.state" && event.payload["state"].as_str().is_some_and(terminal)
        || event.r#type == "extension.cron.state"
            && matches!(
                event.payload["state"].as_str(),
                Some("expired" | "deleted" | "stopped" | "blocked")
            )
        || event.r#type == "extension.agent.state"
        || event.r#type == "extension.input.blocked"
        || event.r#type == "session.state"
}

/// One foreground watch. Each step returns `Break` when the watch is over.
struct Watch<'a> {
    client: &'a ClientPort,
    locale: &'a Locale,
    session: &'a str,
    run: Option<&'a str>,
    jsonMode: bool,
    /// Keeps the watch open for cron work after the watched Run completes.
    cronMode: bool,
    /// Set by a snapshot: committed messages replace model text deltas until
    /// the next assistant message.
    recovering: bool,
    tools: ToolSource<'a>,
}
impl Watch<'_> {
    async fn handleEvent(&mut self, event: &Event) -> Result<ControlFlow<()>> {
        if self.jsonMode {
            crate::output::line(
                serde_json::to_string(event)
                    .map_err(|error| Failure::new("protocol.json", error.to_string()))?,
            );
        } else {
            self.renderEvent(event).await?;
        }
        if event.r#type == "extension.agent.approval.requested" {
            validate("AgentApprovalView", &event.payload)
                .map_err(|error| Failure::new("protocol.invalid", error))?;
            let approval = serde_json::from_value(event.payload.clone())
                .map_err(|error| Failure::new("protocol.invalid", error.to_string()))?;
            crate::agents::handleApproval(
                self.client,
                self.locale,
                self.session,
                &approval,
                self.jsonMode,
            )
            .await?;
        }
        if self.client.isLocal() && event.r#type == "approval.requested" {
            self.decideLocalApproval(event).await?;
        }
        if event.r#type == "run.state" && event.runId.as_deref() == self.run {
            return self.settleRunState(event).await;
        }
        Ok(ControlFlow::Continue(()))
    }

    /// Text-mode rendering of one event.
    async fn renderEvent(&mut self, event: &Event) -> Result<()> {
        let locale = self.locale;
        if event.r#type == "message.committed"
            && (self.recovering || event.payload.get("source").is_some())
        {
            printMessage(&event.payload, locale, &self.tools).await?;
            if event.payload["role"] == "assistant" {
                self.recovering = false;
            }
        } else if event.r#type == "model.text" && !self.recovering {
            crate::output::text(crate::wire::text(&event.payload, "text")?);
            io::stdout()
                .flush()
                .map_err(|_| Failure::new("file.stdout", "Could not write terminal output"))?;
        } else if event.r#type == "extension.sourceMemory.loaded" {
            validate("SourceMemoryContext", &event.payload)
                .map_err(|error| Failure::new("protocol.invalid", error))?;
            if event.payload["sessionId"] != event.sessionId
                || event.payload["runId"].as_str() != event.runId.as_deref()
                || event.payload.get("execution").is_some()
            {
                return Err(Failure::new(
                    "protocol.identity",
                    "Source selection belongs to another Session or Run",
                ));
            }
            if let Some(text) = crate::sourceMemory::context(&event.payload, locale)? {
                crate::output::aside(&text);
            }
        } else if event.r#type == "extension.memory.loaded" {
            validate("MemoryContext", &event.payload)
                .map_err(|error| Failure::new("protocol.invalid", error))?;
            if event.payload["sessionId"].as_str() != Some(event.sessionId.as_str())
                || event.payload["runId"].as_str() != event.runId.as_deref()
            {
                return Err(Failure::new(
                    "protocol.identity",
                    "Memory context belongs to another Session or Run",
                ));
            }
            if let Some(memory) = crate::context::memory(&event.payload, locale)? {
                crate::output::aside(&memory);
            }
        } else if event.r#type == "extension.compaction.committed" {
            if let Some(summary) = crate::context::compaction(&event.payload, locale)? {
                crate::output::aside(&summary);
            }
        } else if event.r#type == "extension.agent.compaction" {
            let agent = event.payload["agentId"].as_str().ok_or_else(|| {
                Failure::new("protocol.invalid", "Agent compaction names no Agent")
            })?;
            crate::output::aside(format_args!(
                "\n{}\n{}",
                locale.t(M::AgentCompacted { agent }),
                crate::context::compactionDetail(&event.payload["compaction"], locale)?
            ));
        } else if event.r#type == "extension.compaction.automatic" {
            if let Some(status) = crate::context::automatic(&event.payload, locale)? {
                crate::output::aside(&status);
            }
        } else if event.r#type == "extension.context.measured" {
            if let Some(measurement) = crate::context::format(&event.payload, locale)? {
                crate::output::aside(format_args!("\n{measurement}"));
            }
        } else if event.r#type == "tool.intent" || event.r#type == "tool.result" {
            let tools = self.tools.catalog().await?;
            if let Some(progress) =
                crate::research::progress(&event.r#type, &event.payload, locale, tools)?
            {
                crate::output::aside(format_args!("\n{progress}"));
            } else if event.r#type == "tool.result"
                && let Some(receipt) = crate::effects::receipt(&event.payload["receipt"], locale)?
            {
                crate::output::aside(format_args!("\n{receipt}"));
            }
        } else if event.r#type == "approval.requested" {
            self.announceApproval(event).await?;
        }
        Ok(())
    }

    /// Text-mode description of a pending approval: its scope, its preview
    /// and the tool call it gates. A remote Host is answered with a separate
    /// command, which is printed here.
    async fn announceApproval(&self, event: &Event) -> Result<()> {
        let locale = self.locale;
        let approval = crate::wire::text(&event.payload, "id")?;
        crate::output::notice("");
        crate::output::showNotice(&crate::views::approvalPending(locale, approval));
        crate::output::notice(crate::effects::workflowScope(&event.payload, locale)?);
        if let Some(notice) = crate::hooks::notice(&event.payload, locale)? {
            crate::output::notice(notice);
        }
        let suggestions = crate::permissionRules::suggestions(&event.payload, locale)?;
        if !self.client.isLocal() && !suggestions.is_empty() {
            crate::output::notice(locale.t(M::ApprovalRememberHint {
                rules: &suggestions.join(" · "),
            }));
        }
        if let Some(preview) = crate::effects::preview(&event.payload["preview"], locale)? {
            crate::output::notice(&preview);
            if !self.client.isLocal() {
                crate::output::notice(format_args!(
                    "armillary approval decide {approval} approve --digest {}",
                    crate::wire::text(&event.payload["preview"], "digest")?
                ));
            }
        }
        if !self.client.isLocal() && event.payload.get("preview").is_none() {
            crate::output::notice(locale.t(M::ApprovalInstruction { approval }));
        }
        let name = crate::wire::text(&event.payload["call"], "name")?;
        let label = self.tools.catalog().await?.label(name, locale);
        crate::output::notice(format_args!(
            "{} · {}\n{}",
            label,
            locale.t(M::ToolArguments),
            serde_json::to_string_pretty(&event.payload["call"]["arguments"])
                .map_err(|error| Failure::new("protocol.json", error.to_string()))?
        ));
        Ok(())
    }

    /// Asks the terminal user to decide an approval of the embedded Host.
    async fn decideLocalApproval(&self, event: &Event) -> Result<()> {
        let approval = event.payload["id"]
            .as_str()
            .ok_or_else(|| Failure::new("protocol.invalid", "Approval has no ID"))?;
        if self.jsonMode || !io::stdin().is_terminal() {
            return Err(Failure::new(
                "approval.localInteractiveRequired",
                "Local approval requires an interactive terminal",
            ));
        }
        crate::output::notice(self.locale.t(M::LocalApproval));
        let input = approvalInput().await?;
        let decision = if input.trim().eq_ignore_ascii_case("y") {
            "approve"
        } else {
            "deny"
        };
        self.client
            .request(AppCommand::Session(SessionCommand::Approve {
                approval: approval.into(),
                decision: decision.into(),
                previewDigest: event.payload["preview"]["digest"]
                    .as_str()
                    .map(str::to_owned),
                remember: None,
                answers: None,
            }))
            .await?;
        Ok(())
    }

    /// Applies a state event of the watched Run: a terminal state ends the
    /// watch unless cron work keeps the foreground.
    async fn settleRunState(&mut self, event: &Event) -> Result<ControlFlow<()>> {
        let state = crate::wire::text(&event.payload, "state")?;
        if terminal(state) {
            if !self.jsonMode {
                crate::output::notice("");
                crate::output::showNotice(&crate::views::runEnded(
                    self.locale,
                    crate::wire::text(&event.payload, "runId")?,
                    state,
                ));
            }
            if state != "completed" {
                return Err(Failure::new("run.incomplete", state));
            }
            if !crate::crons::foregroundWork(self.client, self.session).await? {
                return Ok(ControlFlow::Break(()));
            }
            self.cronMode = true;
            if !self.jsonMode {
                crate::output::notice(self.locale.t(M::CronForeground));
            }
        }
        Ok(ControlFlow::Continue(()))
    }

    async fn handleSnapshot(&mut self, snapshot: &Value) -> Result<ControlFlow<()>> {
        if self.jsonMode {
            crate::output::line(serde_json::json!({"type":"client.snapshot","snapshot":snapshot}));
        } else {
            self.renderSnapshot(snapshot).await?;
            self.recovering = true;
        }
        if let Some(run) = self.run
            && let Some(view) = snapshot["runs"]
                .as_array()
                .and_then(|runs| runs.iter().find(|candidate| candidate["id"] == run))
            && let Some(state) = view["state"].as_str()
            && terminal(state)
        {
            if state != "completed" {
                return Err(Failure::new("run.incomplete", state));
            }
            if !crate::crons::foregroundWork(self.client, self.session).await? {
                return Ok(ControlFlow::Break(()));
            }
            if !self.cronMode && !self.jsonMode {
                crate::output::notice(self.locale.t(M::CronForeground));
            }
            self.cronMode = true;
        }
        Ok(ControlFlow::Continue(()))
    }

    /// Text-mode rendering of a resynchronization snapshot.
    async fn renderSnapshot(&self, snapshot: &Value) -> Result<()> {
        let locale = self.locale;
        crate::output::notice(format_args!("\n{}", locale.t(M::Resynchronized)));
        if let Some(text) = crate::sourceMemory::context(&snapshot["sourceMemoryContext"], locale)?
        {
            crate::output::aside(&text);
        }
        if let Some(memory) = crate::context::memory(&snapshot["memoryContext"], locale)? {
            crate::output::aside(&memory);
        }
        if let Some(status) = crate::context::automatic(&snapshot["automaticCompaction"], locale)? {
            crate::output::aside(&status);
        }
        if let Some(summary) = crate::context::compaction(&snapshot["compaction"], locale)? {
            crate::output::aside(&summary);
        }
        if let Some(measurement) = crate::context::format(&snapshot["contextMeasurement"], locale)?
        {
            crate::output::aside(&measurement);
        }
        for message in snapshot["messages"].as_array().into_iter().flatten() {
            printMessage(message, locale, &self.tools).await?;
        }
        Ok(())
    }
}

async fn printMessage(message: &Value, locale: &Locale, tools: &ToolSource<'_>) -> Result<()> {
    for block in message["blocks"].as_array().into_iter().flatten() {
        let Some(result) = block.get("toolResult") else {
            continue;
        };
        if let Some(progress) =
            crate::research::progress("tool.result", result, locale, tools.catalog().await?)?
        {
            crate::output::notice(&progress);
        } else if let Some(receipt) = crate::effects::receipt(&result["receipt"], locale)? {
            crate::output::line(&receipt);
        }
    }
    if let Some(label) = crate::inputs::sourceLabel(&message["source"]) {
        crate::output::line(locale.t(label));
    }
    if message["role"] == "assistant" || message.get("source").is_some() {
        for block in message["blocks"].as_array().into_iter().flatten() {
            if block["kind"] == "text"
                && let Some(text) = block["text"].as_str()
            {
                crate::output::line(text);
            }
        }
    }
    Ok(())
}

pub(crate) async fn approvalInput() -> Result<String> {
    // Blocking stdin on Tokio's pool keeps Runtime shutdown waiting after Ctrl-C.
    // This detached reader belongs to the foreground process and is never joined.
    let (sender, receiver) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let mut input = String::new();
        let result = io::stdin().read_line(&mut input).map(|_| input);
        // The receiver is gone when the command was interrupted while waiting;
        // nobody is left to take the line.
        let _ = sender.send(result);
    });
    receiver
        .await
        .map_err(|_| Failure::new("file.stdin", "Approval reader stopped"))?
        .map_err(|_| Failure::new("file.stdin", "Could not read approval"))
}
