//! Shared human presentation; wire identities and command/file contents remain untranslated.
use crate::{
    Locale,
    messages::Message as M,
    transport::Result,
    wire::{optionalText, pretty, text},
};
use serde_json::Value;

/// The text of a tool preview, or nothing for a value that is not one: an
/// absent optional preview, or the prepared plan of a Job kind without one.
pub fn preview(value: &Value, locale: &Locale) -> Result<Option<String>> {
    if value["kind"] == "jobInteraction" {
        return Ok(Some(format!(
            "{}\n{}\n{}: {}",
            locale.t(M::InteractJob),
            pretty(&value["jobInteraction"]),
            locale.t(M::PreviewDigest),
            text(value, "digest")?
        )));
    }
    if value["kind"] == "research" {
        let research = &value["research"];
        let action = &research["action"];
        // A search action names its query and a fetch action its URL.
        let input = text(
            &action["request"],
            if action["kind"] == "search" {
                "query"
            } else {
                "url"
            },
        )?;
        let search = match research.get("search") {
            Some(search) => format!(
                "{} · {}@{} · {}@{}",
                text(&search["instance"], "provider")?,
                text(&search["instance"], "id")?,
                search["instance"]["revision"],
                text(&search["recipe"], "id")?,
                search["recipe"]["revision"]
            ),
            None => String::new(),
        };
        return Ok(Some(format!(
            "{}\n{}\n{}: {}\n{}: {}\n{}: {}\n{}",
            locale.t(M::ResearchPreview),
            input,
            locale.t(M::ResearchEgress),
            text(&research["scope"], "egressRef")?,
            locale.t(M::ResearchRequestLimit),
            research["budget"]["maxRequests"],
            locale.t(M::PreviewDigest),
            text(value, "digest")?,
            search
        )));
    }
    if value["kind"] == "mcp" {
        return Ok(Some(format!(
            "{}\n{} · {}\n{}: {}\n{}: {}\n{}: {}",
            locale.t(M::McpPreview),
            text(&value["mcp"], "serverId")?,
            text(&value["mcp"], "remoteName")?,
            locale.t(M::Workspace),
            text(&value["mcp"], "workspaceId")?,
            locale.t(M::McpArgumentsDigest),
            text(&value["mcp"], "argumentsDigest")?,
            locale.t(M::PreviewDigest),
            text(value, "digest")?
        )));
    }

    if value["kind"] == "job" {
        let plan = &value["job"];
        // A Job kind prepares what it will run; only some kinds prepare a tool preview.
        let prepared = match preview(&plan["prepared"], locale)? {
            Some(prepared) => prepared,
            None => pretty(plan),
        };
        return Ok(Some(format!(
            "{}\n{}: {}\n{}: {}\n{}\n{}: {}",
            locale.t(M::JobPreview),
            locale.t(M::JobKind),
            text(plan, "kind")?,
            locale.t(M::CommandExecutorHash),
            text(plan, "executorDigest")?,
            prepared,
            locale.t(M::PreviewDigest),
            text(value, "digest")?
        )));
    }
    if value["kind"] == "command" {
        let command = &value["command"];
        if command["isolation"] == "none" {
            return hostCommand(command, locale).map(Some);
        }
        let fields = [
            (
                M::CommandProgram,
                format!(
                    "{} · {}",
                    text(command, "programId")?,
                    text(command, "program")?
                ),
            ),
            (M::CommandArguments, command["arguments"].to_string()),
            (
                M::CommandWorkspace,
                format!(
                    "{} · {}",
                    text(command, "workspaceId")?,
                    text(command, "cwd")?
                ),
            ),
            (M::CommandIsolation, text(command, "isolation")?.into()),
            (M::CommandNetwork, locale.t(M::CommandNetworkDisabled)),
            (M::CommandEnvironment, command["environment"].to_string()),
            (M::CommandTimeout, command["timeoutSeconds"].to_string()),
            (
                M::CommandOutputLimit,
                command["outputLimitBytes"].to_string(),
            ),
            (
                M::CommandProgramHash,
                text(command, "programSha256")?.into(),
            ),
            (
                M::CommandDirectoryHash,
                text(command, "directoryFingerprint")?.into(),
            ),
            (
                M::CommandExecutorHash,
                text(command, "executorDigest")?.into(),
            ),
            (M::PreviewDigest, text(value, "digest")?.into()),
        ];
        return Ok(Some(format!(
            "{}\n{}",
            locale.t(M::CommandPreview),
            fields
                .into_iter()
                .map(|(key, value)| format!("{}: {value}", locale.t(key)))
                .collect::<Vec<_>>()
                .join("\n")
        )));
    }
    if value["kind"] != "fileChange" {
        return Ok(None);
    }
    let change = &value["fileChange"];
    Ok(Some(format!(
        "{}: {}\n{}: {}\nSHA-256: {} → {}\n{}: {}\n{}\n{}",
        locale.t(M::FileChange),
        text(change, "path")?,
        locale.t(M::FileBefore),
        text(change, "beforeVersion")?,
        text(change, "beforeSha256")?,
        text(change, "afterSha256")?,
        locale.t(M::PreviewDigest),
        text(value, "digest")?,
        locale.t(M::FileDiff),
        text(change, "diff")?
    )))
}
/// The preview a receipt carries; every receipt kind requires one of its own kind.
/// A command that a computer runs as its operator.
fn hostCommand(command: &Value, locale: &Locale) -> Result<String> {
    let mut line = vec![text(command, "program")?.to_owned()];
    for argument in command["arguments"].as_array().into_iter().flatten() {
        let argument = argument.as_str().unwrap_or_default();
        line.push(
            if argument.is_empty() || argument.contains(char::is_whitespace) {
                format!("'{argument}'")
            } else {
                argument.to_owned()
            },
        );
    }
    Ok(format!(
        "{}\n{}\n{}: {}\n{}: {}",
        locale.t(M::CommandPreview),
        line.join(" "),
        locale.t(M::CommandDirectory),
        text(command, "cwd")?,
        locale.t(M::CommandTimeout),
        command["timeoutSeconds"],
    ))
}
fn receiptPreview(value: &Value, locale: &Locale) -> Result<String> {
    preview(value, locale)?.ok_or_else(|| {
        crate::transport::Failure::new("protocol.invalid", "Receipt carries no tool preview")
    })
}
/// The text of an effect receipt, or nothing for a value that is not one.
pub fn receipt(value: &Value, locale: &Locale) -> Result<Option<String>> {
    if value["kind"] == "jobInteraction" {
        let interaction = &value["jobInteraction"];
        return Ok(Some(format!(
            "{}\n{}",
            receiptPreview(&interaction["preview"], locale)?,
            pretty(&interaction["value"])
        )));
    }
    if value["kind"] == "research" {
        let research = &value["research"];
        return Ok(Some(format!(
            "{}\n{}: {}\nSHA-256: {}\n{}: {} · {}: {}",
            locale.t(M::ResearchReceipt),
            locale.t(M::ResearchEvidence),
            text(&research["evidence"], "id")?,
            text(&research["evidence"], "sha256")?,
            locale.t(M::ResearchWireBytes),
            research["wireBytes"],
            locale.t(M::ResearchDecodedBytes),
            research["decodedBytes"]
        )));
    }
    if value["kind"] == "mcp" {
        return Ok(Some(format!(
            "{}\n{}: {}\n{}",
            locale.t(M::McpReceipt),
            locale.t(M::McpResultDigest),
            text(&value["mcp"], "resultDigest")?,
            receiptPreview(&value["mcp"]["preview"], locale)?
        )));
    }

    if value["kind"] == "jobSubmission" {
        return Ok(Some(format!(
            "{}\n{}: {}",
            locale.t(M::JobAccepted),
            locale.t(M::JobId),
            text(&value["jobSubmission"], "jobId")?
        )));
    }
    if value["kind"] == "command" {
        let command = &value["command"];
        return Ok(Some(format!(
            "{}\n{}: {}\n{}: {}\n{}: {}\n{}{}\n{}\n{}{}\n{}\n{}",
            locale.t(M::CommandReceipt),
            locale.t(M::CommandExit),
            command["exitCode"],
            locale.t(M::CommandSignal),
            command["signal"],
            locale.t(M::CommandDuration),
            text(command, "durationMs")?,
            locale.t(M::CommandStdout),
            truncated(command, "stdoutTruncated", locale),
            text(command, "stdout")?,
            locale.t(M::CommandStderr),
            truncated(command, "stderrTruncated", locale),
            text(command, "stderr")?,
            receiptPreview(&command["preview"], locale)?
        )));
    }
    if value["kind"] != "fileChange" {
        return Ok(None);
    }
    let change = &value["fileChange"];
    Ok(Some(format!(
        "{} · {}\n{}: {}\n{}",
        locale.t(M::FileReceipt),
        locale.t(if change["outcome"] == "unchanged" {
            M::FileUnchanged
        } else {
            M::FileApplied
        }),
        locale.t(M::FileAfter),
        text(change, "afterVersion")?,
        receiptPreview(&change["preview"], locale)?
    )))
}
fn truncated(value: &Value, field: &str, locale: &Locale) -> String {
    if value[field] == true {
        format!(" · {}", locale.t(M::CommandTruncated))
    } else {
        String::new()
    }
}

/// One line naming a `JobSummary`: its identifier, kind and state, and why a
/// queued Job waits.
pub fn jobLine(summary: &Value, locale: &Locale) -> Result<String> {
    let mut line = format!(
        "{} · {} · {}",
        text(summary, "id")?,
        text(summary, "kind")?,
        locale.state(text(summary, "state")?)
    );
    if let Some(waiting) = jobAdmission(summary, locale)? {
        line.push_str(" · ");
        line.push_str(&waiting);
    }
    Ok(line)
}
/// Why a queued Job waits, from `JobSummary.admission`; None when the Host
/// reports no reason.
pub fn jobAdmission(summary: &Value, locale: &Locale) -> Result<Option<String>> {
    let Some(admission) = summary.get("admission").filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let stamp = text(admission, "since")?;
    let since = crate::formatDate(stamp)
        .map_err(|error| crate::transport::Failure::new("protocol.invalid", error))?;
    let since = since.as_str();
    let message = match (text(admission, "waitingFor")?, admission["holder"].as_str()) {
        ("workspace", Some("job")) => M::JobWaitingWorkspaceJob {
            job: text(admission, "holderJobId")?,
            since,
        },
        ("workspace", Some("otherSession")) => M::JobWaitingWorkspaceOtherSession { since },
        ("workspace", Some("run")) => M::JobWaitingWorkspaceRun { since },
        ("workspace", Some("external")) => M::JobWaitingWorkspaceExternal { since },
        ("workspace", _) => M::JobWaitingWorkspace { since },
        ("sessionQuota", _) => M::JobWaitingSessionQuota { since },
        ("principalQuota", _) => M::JobWaitingPrincipalQuota { since },
        _ => M::JobWaitingHostCapacity { since },
    };
    Ok(Some(locale.t(message)))
}
/// The text of a `JobView`.
pub fn job(value: &Value, locale: &Locale) -> Result<String> {
    let summary = &value["summary"];
    let outcome = match value.get("outcome") {
        None => locale.t(M::JobPendingResult),
        // An outcome without a receipt is shown by its content.
        Some(outcome) => match receipt(&outcome["receipt"], locale)? {
            Some(receipt) => receipt,
            None => pretty(&outcome["content"]),
        },
    };
    let state = match jobAdmission(summary, locale)? {
        Some(waiting) => format!("{} · {waiting}", locale.state(text(summary, "state")?)),
        None => locale.state(text(summary, "state")?),
    };
    let mut display = format!(
        "{}: {} · {}\n{}: {}\n{}: {}\n{}: {}\n{}\n{}\n{}",
        locale.t(M::JobId),
        text(summary, "id")?,
        state,
        locale.t(M::JobKind),
        text(summary, "kind")?,
        locale.t(M::JobParentRun),
        text(summary, "runId")?,
        locale.t(M::JobOutputCursor),
        text(summary, "outputCursor")?,
        outcome,
        if value["error"].is_null() {
            String::new()
        } else {
            value["error"].to_string()
        },
        optionalText(value, "note")
    );
    if let Some(waits) = value["workflowWaits"]
        .as_array()
        .filter(|entries| !entries.is_empty())
    {
        display.push_str(&format!(
            "\n{}\n{}\n{}",
            locale.t(M::WorkflowWaits),
            locale.t(M::WorkflowWaitHint),
            locale.t(M::WorkflowSignalCommand)
        ));
        for wait in waits {
            display.push_str(&format!(
                "\n{} · {} · {}\n{}: {}",
                text(wait, "stepPath")?,
                locale.t(if wait["kind"] == "timer" {
                    M::WorkflowWaitTimer
                } else if wait["kind"] == "retry" {
                    M::WorkflowRetry
                } else {
                    M::WorkflowWaitSignal
                }),
                locale.state(text(wait, "state")?),
                locale.t(M::WorkflowWaitDeadline),
                crate::waits::timestamp(&wait["deadlineUnixMs"])
            ));
            if wait["wakeUnixMs"].is_number() {
                display.push_str(&format!(
                    "\n{}: {}",
                    locale.t(M::WorkflowWakeTime),
                    crate::waits::timestamp(&wait["wakeUnixMs"])
                ));
            }
            if let Some(signal) = wait["signal"].as_str() {
                display.push_str(&format!("\n{}: {signal}", locale.t(M::WorkflowSignalName)));
            }
            if let Some(key) = wait["idempotencyKey"].as_str() {
                display.push_str(&format!("\n{}: {key}", locale.t(M::WorkflowSignalKey)));
            }
        }
    }
    if let Some(steps) = value["workflowSteps"].as_array() {
        display.push_str(&format!("\n{}", locale.t(M::WorkflowSteps)));
        for step in steps {
            display.push_str(&format!(
                "\n{} · {} {} · {}\n{}: {}\n{}: {}",
                // A step outside any loop or branch is addressed by its node alone.
                match step["stepPath"].as_str() {
                    Some(path) => path,
                    None => text(step, "nodeId")?,
                },
                locale.t(M::WorkflowAttempt),
                step["attempt"],
                locale.state(text(step, "state")?),
                locale.t(M::WorkflowInput),
                step["input"],
                locale.t(M::WorkflowOutput),
                step["output"]
            ));
            if !step["error"].is_null() {
                display.push_str(&format!("\n{}", step["error"]));
            }
            display.push_str(&orchestrationStep(step, locale));
        }
    }
    display.push_str(&orchestration(value, locale)?);
    Ok(display)
}
fn orchestration(value: &Value, locale: &Locale) -> Result<String> {
    let mut text = String::new();
    let budget = &value["workflowBudget"];
    if budget.is_object() {
        text.push_str(&format!(
            "\n{}\n{}: {} / {}\n{}: {} / {}",
            locale.t(M::WorkflowBudget),
            locale.t(M::WorkflowBudgetTurns),
            budget["turns"],
            budget["maxTurns"],
            locale.t(M::WorkflowBudgetTokens),
            budget["chargedTokens"],
            budget["maxOutputTokens"]
        ));
    }
    if let Some(iterations) = value["workflowIterations"].as_array() {
        for item in iterations {
            text.push_str(&format!(
                "\n{} · {} {} · {} · {}",
                item["loopPath"],
                locale.t(M::WorkflowIteration),
                item["iteration"],
                locale.state(crate::wire::text(item, "state")?),
                item["stateDigest"]
            ));
        }
    }
    Ok(text)
}
fn orchestrationStep(step: &Value, locale: &Locale) -> String {
    let mut text = String::new();
    if step["iteration"].is_number() {
        text.push_str(&format!(
            "\n{}: {} · {}",
            locale.t(M::WorkflowIteration),
            step["iteration"],
            step["loopPath"]
        ));
    }
    let output = &step["output"];
    if matches!(output["status"].as_str(), Some("completed" | "exhausted"))
        && output["iterations"].is_number()
    {
        let status = if output["status"] == "exhausted" {
            locale.t(M::StateExhausted)
        } else {
            locale.t(M::StateCompleted)
        };
        text.push_str(&format!(
            "\n{}: {} · {}: {}",
            locale.t(M::WorkflowLoopResult),
            status,
            locale.t(M::WorkflowIterations),
            output["iterations"]
        ));
    }
    let retry = &step["retry"];
    if retry.is_object() {
        let certainty = match retry["certainty"].as_str() {
            Some("notDispatched") => M::WorkflowNotDispatched,
            Some("notExecuted") => M::WorkflowNotExecuted,
            Some("failed") => M::WorkflowKnownFailure,
            _ => M::WorkflowUnknownResult,
        };
        text.push_str(&format!(
            "\n{}: {}\n{}: {}\n{}: {}",
            locale.t(M::WorkflowRetryReason),
            retry["failure"]["code"],
            locale.t(M::WorkflowCertainty),
            locale.t(certainty),
            locale.t(M::WorkflowWakeTime),
            crate::waits::timestamp(&retry["nextEligibleUnixMs"])
        ));
    }
    text
}
/// The text of a `JobOutputPage`.
pub fn jobOutput(value: &Value, locale: &Locale) -> Result<String> {
    let page: armillaryProtocol::JobOutputPage = crate::wire::decode(value)?;
    Ok(jobOutputText(
        &page.entries,
        page.complete,
        page.truncated,
        locale,
    ))
}
/// The text of Job output chunks, marked when more output exists than is shown.
pub fn jobOutputText(
    entries: &[armillaryProtocol::JobOutputChunk],
    complete: bool,
    truncated: bool,
    locale: &Locale,
) -> String {
    let mut text = entries
        .iter()
        .map(|entry| format!("[{}] {}", entry.stream, entry.text))
        .collect::<Vec<_>>()
        .join("");
    if truncated || !complete {
        text.push_str(&format!("\n{}", locale.t(M::JobOutputIncomplete)));
    }
    text
}

/// The Workflow step an approval belongs to; empty for an approval outside a Workflow.
pub fn workflowScope(approval: &Value, locale: &Locale) -> Result<String> {
    let Some(scope) = approval.get("workflow") else {
        return Ok(String::new());
    };
    let scope: armillaryProtocol::WorkflowApprovalScope = crate::wire::decode(scope)?;
    Ok(locale.t(M::WorkflowApprovalScope {
        job: &scope.jobId,
        path: &scope.stepPath,
        attempt: &scope.attempt.to_string(),
    }))
}
