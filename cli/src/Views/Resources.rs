//! Resource views shared by command output and the terminal workbench.
use super::{cell, header, reference};
use crate::{
    Locale,
    Messages::Message as M,
    Present::{Detail, Role, Row, Table, Text, dim, plain, record, span, state},
    Research::{View, ViewKind},
    Transport::Result,
    Wire::{items, number, optionalText, pretty, text},
};
use serde_json::Value;

fn appendTable(
    output: &mut Text,
    table: &Table,
    empty: M<'_>,
    locale: &Locale,
    limit: Option<usize>,
) {
    if table.len() == 0 {
        output.row(vec![dim(locale.t(empty))]);
    } else {
        output.table(table, limit).summary(locale.t(M::ListTotal {
            total: &table.len().to_string(),
        }));
    }
}

fn cursor(output: &mut Text, label: M<'_>, value: Option<&Value>, locale: &Locale) {
    if let Some(value) = value.filter(|value| !value.is_null()) {
        output.row(vec![
            dim(locale.t(label)),
            plain("  "),
            plain(display(value)),
        ]);
    }
}

fn display(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "—".into(),
        other => other.to_string(),
    }
}

fn stateCell(value: &Value, locale: &Locale) -> Row {
    if let Some(name) = value.as_str() {
        state(locale, name)
    } else {
        vec![dim(locale.t(M::ValueNone))]
    }
}

pub fn agents(value: &Value, locale: &Locale, limit: Option<usize>) -> Result<Text> {
    let Some(entries) = value["items"].as_array() else {
        return agentDetail(value, locale);
    };
    let mut output = Text::lines(&locale.t(M::AgentHelp));
    let mut table = header(
        locale,
        [
            M::ColumnItem,
            M::ColumnName,
            M::AgentExecution,
            M::ColumnState,
        ],
    );
    for item in entries {
        let identity = &item["identity"];
        let (id, name) = if identity.is_object() {
            let name = match identity["name"].as_str() {
                Some(name) => name,
                None => text(identity, "alias")?,
            };
            (text(identity, "id")?, name)
        } else {
            (text(item, "id")?, optionalText(item, "kind"))
        };
        let execution = &item["execution"];
        let status = if execution.is_object() {
            &execution["state"]
        } else {
            &item["state"]
        };
        table.push(vec![
            cell(id),
            cell(name),
            cell(display(match item.get("execution") {
                Some(execution) => &execution["id"],
                None => &item["id"],
            })),
            stateCell(status, locale),
        ]);
    }
    appendTable(&mut output, &table, M::AgentEmptyList, locale, limit);
    cursor(&mut output, M::After, value.get("nextCursor"), locale);
    for item in entries {
        if item.get("identity").is_some()
            || item.get("budget").is_some()
            || item.get("preview").is_some()
        {
            output.blank().append(agentDetail(item, locale)?);
        }
    }
    output.blank().line(locale.t(M::AgentCommands));
    Ok(output)
}

fn agentDetail(value: &Value, locale: &Locale) -> Result<Text> {
    let mut output = Text::default();
    let mut fields = Detail::default();
    if let Some(identity) = value.get("identity") {
        fields
            .text(locale.t(M::ColumnItem), text(identity, "id")?)
            .text(
                locale.t(M::ColumnName),
                match identity["name"].as_str() {
                    Some(name) => name,
                    None => text(identity, "alias")?,
                },
            )
            .text(
                locale.t(M::AgentParent),
                display(&identity["parentAgentId"]),
            )
            .text(
                locale.t(M::AgentDefinition),
                reference(&identity["definition"])?,
            );
    }
    let execution = match value.get("execution") {
        Some(execution) => execution,
        None => value,
    };
    if execution.get("budget").is_some() {
        let usage = &execution["usage"];
        let allocated = ["ownTokens", "reservedTokens", "delegatedTokens"]
            .into_iter()
            .try_fold(0u128, |total, key| {
                number(usage, key).map(|count| total + u128::from(count))
            })?;
        fields
            .text(locale.t(M::AgentExecution), text(execution, "id")?)
            .push(
                locale.t(M::ColumnState),
                state(locale, text(execution, "state")?),
            )
            .text(locale.t(M::AgentParent), display(&execution["origin"]))
            .text(
                locale.t(M::AgentMode),
                locale.t(if execution["mode"] == "foreground" {
                    M::AgentForeground
                } else {
                    M::AgentBackground
                }),
            )
            .text(locale.t(M::AgentDeadline), text(execution, "deadlineAt")?)
            .text(
                locale.t(M::AgentBudget),
                format!("{allocated} / {}", execution["budget"]["maxOutputTokens"]),
            )
            .text(
                locale.t(M::AgentTurns),
                format!("{} / {}", usage["turns"], execution["budget"]["maxTurns"]),
            );
        if let Some(checkpoint) = execution.get("compaction") {
            fields.text(
                locale.t(M::AgentCompaction),
                crate::Context::compactionDetail(checkpoint, locale)?,
            );
        }
        if let Some(error) = execution.get("error") {
            fields.text(locale.t(M::ColumnReason), display(&error["code"]));
        }
        output.rows(fields.rows());
        if let Some(text) = execution["resultText"].as_str() {
            output.append(Text::lines(text));
        }
    } else if let Some(kind) = value["kind"].as_str() {
        fields
            .text(
                locale.t(M::ColumnKind),
                locale.t(if kind == "model" {
                    M::ActivityModel
                } else {
                    M::ActivityTool
                }),
            )
            .text(locale.t(M::ColumnItem), text(value, "id")?)
            .push(
                locale.t(M::ColumnState),
                state(locale, text(value, "state")?),
            );
        output.rows(fields.rows()).append(record(value));
        if let Some(preview) = crate::Effects::preview(&value["preview"], locale)? {
            output.append(Text::lines(&preview));
        }
    } else if value.get("identity").is_some() {
        output.rows(fields.rows());
    } else {
        if value.get("pending").is_some() {
            output.line(locale.t(M::AgentPending));
        }
        output.append(record(value));
    }
    Ok(output)
}

pub fn crons(value: &Value, locale: &Locale, limit: Option<usize>) -> Result<Text> {
    let mut output = Text::lines(&locale.t(M::CronHelp));
    let mut details = Text::default();
    if let Some(pending) = value.get("pending") {
        output
            .heading(locale.t(M::CronPending))
            .append(record(pending));
    }
    let mut schedules = header(
        locale,
        [M::ColumnItem, M::ColumnState, M::ColumnKind, M::CronNext],
    );
    let mut fires = header(locale, [M::ColumnItem, M::InputId, M::CronNominal]);
    let entries = ["items", "recent"]
        .into_iter()
        .flat_map(|key| value[key].as_array().into_iter().flatten());
    let entries = entries.chain(value.get("id").map(|_| value));
    for entry in entries {
        let id = text(entry, "id")?;
        if let Some(request) = entry.get("request") {
            let when = format!(
                "{} · {}",
                text(request, "cron")?,
                text(request, "timezone")?
            );
            schedules.push(vec![
                cell(id),
                state(locale, text(entry, "state")?),
                cell(when),
                cell(display(&entry["nextDueUnixMs"])),
            ]);
            let mut detail = Detail::default();
            detail.text(locale.t(M::ColumnItem), id).text(
                locale.t(M::ColumnKind),
                locale.t(if entry["durable"] == true {
                    M::CronDurable
                } else {
                    M::CronHostLifetime
                }),
            );
            details
                .blank()
                .rows(detail.rows())
                .append(Text::lines(text(request, "prompt")?));
        } else {
            fires.push(vec![
                cell(id),
                cell(text(entry, "inputId")?),
                cell(display(&entry["nominalUnixMs"])),
            ]);
        }
        if let Some(error) = entry.get("error") {
            details.row(vec![span(text(error, "code")?, Role::Bad)]);
        }
    }
    if schedules.len() > 0 {
        output.heading(locale.t(M::Crons)).table(&schedules, limit);
    }
    if fires.len() > 0 {
        output.heading(locale.t(M::CronFires)).table(&fires, limit);
    }
    if schedules.len() + fires.len() == 0 && value.get("pending").is_none() {
        output.line(locale.t(M::CronEmpty));
    }
    output.append(details);
    cursor(&mut output, M::Before, value.get("before"), locale);
    output.blank().line(locale.t(M::CronCommands));
    Ok(output)
}

pub fn hooks(value: &Value, locale: &Locale, limit: Option<usize>) -> Result<Text> {
    use ArmillaryProtocol::HookEvent;
    let hooks: ArmillaryProtocol::HookList = crate::Wire::decode(value)?;
    let mut output = Text::default();
    let mut table = header(
        locale,
        [
            M::ColumnItem,
            M::ColumnVersion,
            M::HookEvent,
            M::HookTools,
            M::Workspace,
            M::CommandTimeout,
        ],
    );
    for item in hooks.items {
        table.push(vec![
            cell(item.hook),
            cell(item.version),
            cell(locale.t(crate::Hooks::eventLabel(&item.event))),
            cell(match (item.event, item.tools) {
                (_, Some(tools)) => tools.join(", "),
                (HookEvent::PreToolUse | HookEvent::PostToolUse, None) => locale.t(M::HookAllTools),
                _ => "—".into(),
            }),
            cell(item.workspaces.join(", ")),
            cell(item.timeoutSeconds.to_string()),
        ]);
    }
    appendTable(&mut output, &table, M::HookEmpty, locale, limit);
    Ok(output)
}

pub fn permissionRules(value: &Value, locale: &Locale, limit: Option<usize>) -> Result<Text> {
    let mut output = Text::default();
    let mut table = header(
        locale,
        [
            M::PermissionRuleCovers,
            M::PermissionRuleScope,
            M::ColumnItem,
        ],
    );
    for item in crate::PermissionRules::list(value)?.items {
        table.push(vec![
            cell(crate::PermissionRules::label(&item.rule, locale)),
            cell(match &item.sessionId {
                Some(session) => format!("{} · {session}", item.workspaceId),
                None => item.workspaceId,
            }),
            cell(item.id),
        ]);
    }
    appendTable(&mut output, &table, M::PermissionRuleEmpty, locale, limit);
    Ok(output)
}

pub fn mcp(value: &Value, locale: &Locale, limit: Option<usize>) -> Result<Text> {
    let mut output = Text::lines(&locale.t(M::McpProbeNote));
    if value.get("serverId").is_some() {
        let discovery: ArmillaryProtocol::McpDiscovery = crate::Wire::decode(value)?;
        let mut detail = Detail::default();
        detail
            .text(locale.t(M::ColumnItem), &discovery.serverId)
            .text(locale.t(M::ColumnProtocol), &discovery.protocolVersion);
        if let Some(info) = discovery.serverInfo {
            detail
                .text(locale.t(M::ColumnName), info.name)
                .text(locale.t(M::ColumnVersion), info.version);
        }
        output.rows(detail.rows());
        let mut table = header(locale, [M::ColumnTool, M::CandidateDigest]);
        for item in &discovery.tools {
            table.push(vec![cell(&item.name), cell(&item.digest)]);
        }
        appendTable(&mut output, &table, M::McpEmpty, locale, limit);
        for item in discovery.tools {
            output.heading(item.name).append(record(&item.descriptor));
        }
    } else {
        let connections: ArmillaryProtocol::McpConnectionList = crate::Wire::decode(value)?;
        let mut table = header(
            locale,
            [
                M::ColumnItem,
                M::ColumnProtocol,
                M::McpTransport,
                M::ColumnState,
                M::McpCapacity,
                M::CommandTimeout,
                M::Workspace,
                M::McpTools,
            ],
        );
        for item in connections.items {
            let status = match item.state {
                ArmillaryProtocol::McpConnectionState::Idle => M::McpIdle,
                ArmillaryProtocol::McpConnectionState::Connected => M::McpConnected,
                ArmillaryProtocol::McpConnectionState::Unavailable => M::McpUnavailable,
            };
            table.push(vec![
                cell(item.id),
                cell(item.protocolVersion),
                cell(crate::Wire::name(&item.transport)?),
                cell(locale.t(status)),
                cell(format!(
                    "{}/{}",
                    item.activeConnections, item.maxConnections
                )),
                cell(item.timeoutSeconds.to_string()),
                cell(item.workspaces.join(", ")),
                cell(item.tools.join(", ")),
            ]);
        }
        appendTable(&mut output, &table, M::McpEmpty, locale, limit);
    }
    Ok(output)
}

pub fn composition(value: &Value, locale: &Locale, limit: Option<usize>) -> Result<Text> {
    let capabilities: ArmillaryProtocol::SessionCapabilities = crate::Wire::decode(value)?;
    let mut output = Text::default();
    let mut table = header(
        locale,
        [
            M::CapabilityAlias,
            M::CapabilityBinding,
            M::Composition,
            M::CapabilityModel,
            M::CapabilityDriver,
        ],
    );
    for (alias, resolved) in &capabilities.bindings {
        let binding = &resolved.binding;
        let instance = &resolved.instance;
        table.push(vec![
            cell(alias),
            cell(format!("{}@{}", binding.id, binding.revision)),
            cell(format!(
                "{}@{}",
                resolved.capability.id, resolved.capability.revision
            )),
            cell(match &binding.model {
                Some(model) => model.as_str(),
                None => "—",
            }),
            cell(format!(
                "{} · {}@{}",
                instance.driver, instance.id, instance.revision
            )),
        ]);
    }
    appendTable(&mut output, &table, M::CompositionEmpty, locale, limit);
    for (alias, resolved) in capabilities.bindings {
        if resolved
            .binding
            .parameters
            .as_object()
            .is_some_and(|parameters| !parameters.is_empty())
        {
            output
                .heading(format!("{} · {alias}", locale.t(M::CapabilityParameters)))
                .append(record(&resolved.binding.parameters));
        }
    }
    Ok(output)
}

pub fn skills(snapshot: Option<&Value>, locale: &Locale, limit: Option<usize>) -> Result<Text> {
    let mut output = Text::lines(&locale.t(M::SkillCommandsHelp));
    output.line(locale.t(M::CompactHelp));
    output.line(locale.t(M::AutocompactHelp));
    output.line(locale.t(M::SettingsHelp));
    let mut table = header(
        locale,
        [M::SkillCommands, M::ColumnVersion, M::ColumnDescription],
    );
    if let Some(definitions) =
        snapshot.and_then(|snapshot| snapshot["configSnapshot"]["skillDefinitions"].as_object())
    {
        for (alias, skill) in definitions
            .iter()
            .filter(|(_, skill)| skill["userInvocable"] != false)
        {
            table.push(vec![
                cell(format!("/{alias}")),
                cell(reference(skill)?),
                cell(text(skill, "description")?),
            ]);
        }
    }
    appendTable(&mut output, &table, M::SkillCommandsEmpty, locale, limit);
    Ok(output)
}

pub fn candidates(value: &Value, locale: &Locale, limit: Option<usize>) -> Result<Text> {
    let mut output = Text::lines(&locale.t(M::CandidateTerminalHelp));
    output.line(locale.t(M::CandidatePreviewHelp));
    if value.get("mutation").is_some() {
        output
            .heading(locale.t(M::CandidatePending))
            .append(record(value));
        return Ok(output);
    }
    if let Some(entries) = value["items"].as_array() {
        let mut table = header(
            locale,
            [
                M::CandidateAttempt,
                M::CandidateDigest,
                M::CandidateId,
                M::CandidateOwner,
                M::ColumnKind,
            ],
        );
        for selection in entries {
            table.push(vec![
                cell(text(selection, "attemptId")?),
                cell(text(selection, "resultDigest")?),
                cell(display(&selection["candidateId"])),
                cell(display(&selection["owner"])),
                cell(locale.t(candidatePolicy(selection))),
            ]);
        }
        appendTable(&mut output, &table, M::CandidateEmpty, locale, limit);
        if limit.is_some_and(|limit| {
            table
                .rows(None)
                .iter()
                .any(|row| crate::Present::width(row) > limit)
        }) {
            let mut attempts = Detail::default();
            for selection in entries {
                attempts.text(locale.t(M::CandidateAttempt), text(selection, "attemptId")?);
            }
            output.blank().rows(attempts.rows());
        }
    } else {
        let selected = value
            .get("selection")
            .or_else(|| value.get("attemptId").map(|_| value));
        if let Some(selection) = selected {
            let mut detail = Detail::default();
            detail
                .text(locale.t(M::CandidateAttempt), text(selection, "attemptId")?)
                .text(
                    locale.t(M::CandidateDigest),
                    text(selection, "resultDigest")?,
                )
                .text(locale.t(M::CandidateOwner), display(&selection["owner"]));
            output.blank().rows(detail.rows());
            output.line(locale.t(candidatePolicy(selection)));
            output.line(match selection["candidateId"].as_str() {
                Some(id) => locale.t(M::CandidateSelected { id }),
                None => locale.t(M::CandidateUnselected),
            });
        }
        if let Some(entries) = value["candidates"].as_array() {
            let mut table = header(locale, [M::CandidateId, M::ColumnItem]);
            for candidate in entries {
                let id = text(candidate, "id")?;
                table.push(vec![cell(id), cell(display(&candidate["index"]))]);
            }
            appendTable(&mut output, &table, M::CandidateEmpty, locale, limit);
            for candidate in entries {
                output.heading(text(candidate, "id")?);
                // JSON preserves the exact inert preview, including escaped control characters.
                output.append(Text::lines(&pretty(&candidate["blocks"])));
            }
        }
    }
    if value.get("items").is_none()
        && value.get("selection").is_none()
        && value.get("attemptId").is_none()
        && value.get("candidates").is_none()
    {
        if value.is_null() {
            output.line(locale.t(M::CandidateEmpty));
        } else {
            output.append(record(value));
        }
    }
    if let Some(next) = value["nextSequence"].as_u64() {
        output.row(vec![dim(format!("/candidate list {next}"))]);
    }
    Ok(output)
}

fn candidatePolicy(selection: &Value) -> M<'static> {
    match selection["policy"]["kind"].as_str() {
        Some("manual") => M::CandidatePolicyManual,
        Some("index") => M::CandidatePolicyIndex,
        _ => M::CandidatePolicyModel,
    }
}

pub fn draft(value: &Value, locale: &Locale, _limit: Option<usize>) -> Result<Text> {
    let mut output = Text::lines(&locale.t(M::RecipeEditorHint));
    if let Some(configuration) = value.get("configuration") {
        let mut metadata = value.clone();
        metadata
            .as_object_mut()
            .expect("Draft response is an object")
            .remove("configuration");
        output
            .blank()
            .append(record(&metadata))
            .blank()
            .append(Text::lines(&pretty(configuration)));
    } else {
        output.blank().append(record(value));
    }
    Ok(output)
}

pub fn research(view: &View, locale: &Locale, limit: Option<usize>) -> Result<Text> {
    let value = &view.value;
    let mut output = Text::default();
    match view.kind {
        ViewKind::Providers => {
            output.line(locale.t(if value["sessionToolsAvailable"] == true {
                M::ResearchToolsAvailable
            } else {
                M::ResearchToolsUnavailable
            }));
            let mut detail = Detail::default();
            detail.text(locale.t(M::ResearchEgress), display(&value["egressRefs"]));
            output.rows(detail.rows());
            let mut table = header(locale, [M::ColumnItem, M::ColumnDescription]);
            for provider in items(value, "providers")? {
                table.push(vec![
                    cell(text(provider, "id")?),
                    cell(optionalText(provider, "description")),
                ]);
            }
            appendTable(&mut output, &table, M::ListEmpty, locale, limit);
            for provider in items(value, "providers")? {
                output
                    .heading(format!(
                        "{} · {}",
                        text(provider, "id")?,
                        locale.t(M::ResearchParameters)
                    ))
                    .append(record(&provider["parametersSchema"]));
            }
        }
        ViewKind::Evidence if value.get("originalUrl").is_none() => {
            let mut detail = Detail::default();
            detail
                .text(locale.t(M::SessionId), text(value, "sessionId")?)
                .text(
                    locale.t(M::ResearchRetrievedAt),
                    display(&value["retrievedAt"]),
                )
                .text(locale.t(M::Instance), reference(&value["instance"])?);
            output
                .line(locale.t(M::ResearchStoredNote))
                .rows(detail.rows());
            if value["truncated"] == true {
                output.line(locale.t(M::ResearchTruncated));
            }
            output.append(Text::lines(text(value, "query")?));
            let mut table = header(locale, [M::ColumnItem, M::ColumnName, M::ResearchFinalUrl]);
            for item in items(value, "results")? {
                table.push(vec![
                    cell(number(item, "rank")?.to_string()),
                    cell(text(item, "title")?),
                    cell(text(item, "url")?),
                ]);
            }
            appendTable(&mut output, &table, M::ListEmpty, locale, limit);
            for item in items(value, "results")? {
                output
                    .heading(text(item, "title")?)
                    .line(text(item, "url")?)
                    .append(Text::lines(text(item, "snippet")?));
            }
            if value["partialErrors"]
                .as_array()
                .is_some_and(|entries| !entries.is_empty())
            {
                output
                    .heading(locale.t(M::ResearchPartialErrors))
                    .append(record(&value["partialErrors"]));
            }
        }
        ViewKind::Evidence => return researchPage(value, locale),
        ViewKind::Configuration => {
            output
                .line(locale.t(M::ConfigEffect))
                .append(Text::lines(&pretty(value)));
        }
        ViewKind::Session => {
            output
                .line(locale.t(M::ResearchSession))
                .line(locale.t(M::ConfigEffect));
            if value["resolved"].is_null() {
                output.line(locale.t(M::ResearchNoBinding));
            }
            output.append(record(value));
        }
        ViewKind::Pending | ViewKind::Collection => {
            output
                .line(locale.t(if matches!(view.kind, ViewKind::Pending) {
                    M::ResearchPendingHelp
                } else {
                    M::ResearchCollected
                }))
                .append(record(value));
        }
    }
    Ok(output)
}

fn researchPage(value: &Value, locale: &Locale) -> Result<Text> {
    let mut output = Text::lines(&locale.t(M::ResearchStoredNote));
    let mut detail = Detail::default();
    detail
        .text(locale.t(M::SessionId), text(value, "sessionId")?)
        .text(
            locale.t(M::ResearchRetrievedAt),
            display(&value["retrievedAt"]),
        )
        .text(
            locale.t(M::ResearchOriginalUrl),
            text(value, "originalUrl")?,
        )
        .text(locale.t(M::ResearchFinalUrl), text(value, "finalUrl")?)
        .text(
            locale.t(M::ColumnKind),
            format!(
                "HTTP {} · {} · {}",
                value["status"],
                text(value, "mediaType")?,
                text(value, "parser")?
            ),
        )
        .text(
            locale.t(M::ResearchTextRange),
            format!("{}–{}", value["text"]["start"], value["text"]["end"]),
        )
        .text("SHA-256", text(&value["raw"], "sha256")?);
    output.rows(detail.rows());
    if value["truncated"] == true {
        output.line(locale.t(M::ResearchTruncated));
    }
    if let Some(reason) = value.get("unsupportedReason") {
        output.append(record(reason));
    }
    output
        .blank()
        .append(Text::lines(text(&value["text"], "text")?));
    Ok(output)
}

pub fn sourceMemory(value: &Value, locale: &Locale, limit: Option<usize>) -> Result<Text> {
    let mut output = Text::lines(&locale.t(M::SourceMemoryTitle));
    let entries = value.as_array().or_else(|| value["items"].as_array());
    if let Some(entries) = entries {
        let mut table = header(
            locale,
            [M::SourceMemorySourceId, M::ColumnRevision, M::ColumnState],
        );
        for entry in entries {
            let source = entry.get("source").unwrap_or(&entry["citation"]["source"]);
            table.push(vec![
                cell(display(match source.get("sourceId") {
                    Some(id) => id,
                    None => &entry["id"],
                })),
                cell(display(&source["revision"])),
                stateCell(&entry["state"], locale),
            ]);
        }
        appendTable(&mut output, &table, M::SourceMemoryEmpty, locale, limit);
        for entry in entries {
            sourceMemoryDetail(entry, locale, &mut output)?;
        }
    } else {
        sourceMemoryDetail(value, locale, &mut output)?;
        if output.rows.len() == 1 {
            output.line(locale.t(M::SourceMemoryEmpty));
        }
    }
    for key in ["nextOffset", "nextAfterId"] {
        cursor(&mut output, M::After, value.get(key), locale);
    }
    Ok(output)
}

fn sourceMemoryDetail(value: &Value, locale: &Locale, output: &mut Text) -> Result<()> {
    if let Some(entries) = value.as_array() {
        for entry in entries {
            sourceMemoryDetail(entry, locale, output)?;
        }
        return Ok(());
    }
    let mut detail = Detail::default();
    if let Some(source) = value.get("source").filter(|_| value.get("bytes").is_some()) {
        detail
            .text(locale.t(M::SourceMemorySourceId), text(source, "sourceId")?)
            .text(locale.t(M::ColumnRevision), display(&source["revision"]))
            .push(
                locale.t(M::ColumnState),
                state(locale, text(value, "state")?),
            )
            .text(locale.t(M::FieldOutputBytes), display(&value["bytes"]));
    } else if let Some(id) = value["id"].as_str() {
        detail.text(locale.t(M::ColumnItem), id);
        if value.get("state").is_some() {
            detail.push(locale.t(M::ColumnState), stateCell(&value["state"], locale));
        }
    }
    let source = &value["citation"]["source"];
    if source.is_object() {
        let space = &source["space"];
        detail
            .text(
                locale.t(M::SourceMemoryScope),
                format!(
                    "{} / {}",
                    display(&space["authority"]),
                    display(&space["spaceId"])
                ),
            )
            .text(
                locale.t(M::SourceMemorySourceId),
                display(&source["sourceId"]),
            )
            .text(locale.t(M::ColumnRevision), display(&source["revision"]));
    }
    for (key, label) in [
        ("identity", M::SourceMemoryScope),
        ("grantId", M::SourceMemoryGrant),
        ("errorCode", M::ColumnReason),
    ] {
        if let Some(field) = value.get(key) {
            detail.text(locale.t(label), display(field));
        }
    }
    output.rows(detail.rows());
    if let Some(content) = value["content"].as_str() {
        output.blank().append(Text::lines(content));
    }
    if value.get("publicKey").is_some() {
        output.heading(locale.t(M::SourceMemoryIdentity));
    }
    if value.get("publicKey").is_some() || value.get("payload").is_some() {
        output.append(Text::lines(&pretty(value)));
    }
    if value.get("preparedSources").is_some() {
        for (done, total) in [
            ("preparedSources", "sourceCount"),
            ("writtenChunks", "chunkCount"),
        ] {
            output.line(locale.t(M::SourceMemoryProgress {
                id: text(value, "id")?,
                state: &locale.state(text(value, "state")?),
                done: &display(&value[done]),
                total: &display(&value[total]),
            }));
        }
    }
    if let Some(stages) = value["stages"].as_array() {
        for stage in stages {
            output.line(locale.t(M::SourceMemoryStage {
                stage: text(stage, "name")?,
                state: &locale.state(text(stage, "state")?),
                reason: optionalText(stage, "reason"),
            }));
        }
    }
    if value.get("sourceWatermark").is_some() {
        output.line(locale.t(M::SourceMemoryWatermarks {
            source: &display(&value["sourceWatermark"]),
            index: &display(&value["indexWatermark"]),
        }));
    }
    if value.get("withheld").is_some() {
        output.line(locale.t(M::SourceMemoryWithheld {
            withheld: &display(&value["withheld"]),
            truncated: &display(&value["truncated"]),
        }));
    }
    for key in [
        "document", "version", "receipt", "captures", "indexes", "grants",
    ] {
        if let Some(nested) = value.get(key) {
            sourceMemoryDetail(nested, locale, output)?;
        }
    }
    Ok(())
}

pub fn gateway(
    value: &Value,
    locale: &Locale,
    limit: Option<usize>,
    detail: Option<Text>,
) -> Result<Text> {
    let mut output = Text::default();
    if let Some(entries) = value["items"].as_array() {
        let usage = entries
            .first()
            .is_some_and(|item| item.get("attempt").is_some());
        let mut table = header(
            locale,
            [
                if usage {
                    M::GatewayUsageAttempt
                } else {
                    M::ColumnItem
                },
                M::ColumnModel,
                M::ColumnState,
            ],
        );
        for item in entries {
            if let Some(attempt) = item.get("attempt") {
                table.push(vec![
                    cell(text(attempt, "attemptId")?),
                    cell(display(&attempt["decision"]["target"]["model"])),
                    stateCell(&attempt["state"], locale),
                ]);
            } else {
                let id = item["id"]
                    .as_str()
                    .or_else(|| item["name"].as_str())
                    .or_else(|| item["model"].as_str());
                table.push(vec![
                    id.map_or_else(|| vec![dim(locale.t(M::ValueNone))], cell),
                    cell(display(&item["providerModel"])),
                    stateCell(&item["state"], locale),
                ]);
            }
        }
        appendTable(&mut output, &table, M::GatewayUsageNone, locale, limit);
        if detail.is_none() && !entries.is_empty() {
            output.blank().append(record(value));
        }
        if detail.is_none() {
            for key in ["nextId", "nextSequence"] {
                cursor(&mut output, M::GatewayNext, value.get(key), locale);
            }
        }
    }
    if let Some(detail) = detail {
        output.blank().append(detail);
    } else if value.get("items").is_none() {
        output.append(record(value));
    }
    Ok(output)
}
