//! Views of what the Host answers: tables for lists, label and value rows
//! for single objects. A view reads a response that its boundary has
//! validated and returns rows; it writes nothing.
use crate::{
    Locale,
    app::commands::CommandSpec,
    messages::Message as M,
    present::{Detail, Role, Row, Table, Text, dim, plain, shortId, span, state},
    transport::{Failure, Result},
    wire::{decode, items, optionalText, pretty, text},
};
pub mod resources;
use armillaryProtocol::{AttentionKind, AttentionList, WorktreeList, WorktreeState};
use serde_json::Value;

fn cell(text: impl AsRef<str>) -> Row {
    vec![plain(text)]
}
fn header<const COUNT: usize>(locale: &Locale, labels: [M<'static>; COUNT]) -> Table {
    Table::new(labels.map(|label| locale.t(label)))
}
/// A date as lists and details show it.
fn date(stamp: &str) -> Result<String> {
    crate::formatDate(stamp).map_err(|error| Failure::new("protocol.invalid", error))
}
fn none(locale: &Locale) -> Row {
    vec![dim(locale.t(M::ValueNone))]
}
/// A versioned reference as `id@revision`.
pub(crate) fn reference(value: &Value) -> Result<String> {
    Ok(format!(
        "{}@{}",
        text(value, "id")?,
        crate::wire::number(value, "revision")?
    ))
}
/// A table with its count, or the text that says it is empty.
fn listed(locale: &Locale, table: Table, empty: M<'_>, limit: Option<usize>) -> Text {
    let mut shown = Text::default();
    if table.len() == 0 {
        shown.row(vec![dim(locale.t(empty))]);
        return shown;
    }
    shown.rows(table.rows(limit));
    shown.summary(locale.t(M::ListTotal {
        total: &table.len().to_string(),
    }));
    shown
}
/// The cursor of the next page, when the Host says there is one.
fn more(locale: &Locale, shown: &mut Text, next: Option<&str>) {
    if let Some(after) = next {
        shown.row(vec![dim(locale.t(M::ListNext { after }))]);
    }
}
fn worktree(locale: &Locale, session: &Value) -> Result<Row> {
    Ok(match session.get("worktree") {
        Some(worktree) => vec![
            plain(text(worktree, "name")?),
            dim(format!(" · {}", text(worktree, "branch")?)),
        ],
        None => none(locale),
    })
}

/// A Session by its short identifier, with its name and tags.
fn titled(session: &Value) -> Result<Row> {
    let mut row = vec![span(shortId(text(session, "id")?), Role::Strong)];
    if let Some(name) = session["name"].as_str() {
        row.push(plain(format!("  {name}")));
    }
    for tag in session["tags"].as_array().into_iter().flatten() {
        row.push(dim(format!(" #{}", tag.as_str().unwrap_or_default())));
    }
    Ok(row)
}

/// The Sessions of a Host as a table.
pub fn sessionTable<'a>(
    locale: &Locale,
    sessions: impl IntoIterator<Item = &'a Value>,
) -> Result<Table> {
    let mut table = header(
        locale,
        [
            M::ColumnSession,
            M::ColumnState,
            M::ColumnWorkspace,
            M::ColumnWorktree,
            M::ColumnRecipe,
            M::ColumnCreated,
        ],
    );
    for session in sessions {
        table.push(vec![
            titled(session)?,
            state(locale, text(session, "state")?),
            cell(&place(session)?),
            worktree(locale, session)?,
            cell(text(&session["recipe"], "id")?),
            vec![dim(date(text(session, "createdAt")?)?)],
        ]);
    }
    Ok(table)
}
/// The Sessions of a Host.
pub fn sessions(locale: &Locale, list: &Value, limit: Option<usize>) -> Result<Text> {
    let sessions = list
        .as_array()
        .ok_or_else(|| Failure::new("protocol.invalid", "Expected session list"))?;
    Ok(listed(
        locale,
        sessionTable(locale, sessions)?,
        M::ListEmpty,
        limit,
    ))
}
/// Where a Session works: a folder of a computer, or a workspace of the Host.
pub(crate) fn place(session: &Value) -> Result<String> {
    Ok(match session.get("folder") {
        Some(place) => {
            let folder = &place["folder"];
            format!("{} · {}", text(folder, "computer")?, text(folder, "path")?)
        }
        None => text(session, "workspaceId")?.to_owned(),
    })
}
fn sessionDetail(locale: &Locale, session: &Value) -> Result<Detail> {
    let mut detail = Detail::default();
    detail.push(
        locale.t(M::ColumnSession),
        vec![span(text(session, "id")?, Role::Strong)],
    );
    let mut status = state(locale, text(session, "state")?);
    status.push(dim(format!(
        " · {}",
        locale.state(text(session, "activity")?)
    )));
    detail.push(locale.t(M::ColumnState), status);
    if let Some(name) = session["name"].as_str() {
        detail.text(locale.t(M::ColumnName), name);
    }
    if let Some(tags) = session["tags"].as_array() {
        detail.text(locale.t(M::SessionTags), words(tags));
    }
    detail.text(locale.t(M::ColumnRecipe), text(&session["recipe"], "id")?);
    if let Some(model) = session.get("model") {
        detail.text(locale.t(M::ColumnModel), reference(model)?);
    }
    detail.text(locale.t(M::ColumnWorkspace), place(session)?);
    if session.get("worktree").is_some() {
        detail.push(locale.t(M::ColumnWorktree), worktree(locale, session)?);
    }
    detail.text(
        locale.t(M::ColumnCreated),
        date(text(session, "createdAt")?)?,
    );
    Ok(detail)
}
/// One Session, as a lifecycle command answers.
pub fn session(locale: &Locale, session: &Value) -> Result<Text> {
    let mut shown = Text::default();
    shown.rows(sessionDetail(locale, session)?.rows());
    Ok(shown)
}
fn runs(locale: &Locale, list: &[Value]) -> Result<Table> {
    let mut table = header(locale, [M::ColumnRun, M::ColumnState, M::ColumnCreated]);
    for run in list {
        table.push(vec![
            cell(text(run, "id")?),
            state(locale, text(run, "state")?),
            vec![dim(date(text(run, "createdAt")?)?)],
        ]);
    }
    Ok(table)
}
/// The approvals a Session waits for, with the ID a decision takes.
pub fn approvals(locale: &Locale, list: &[Value]) -> Result<Table> {
    let mut table = header(
        locale,
        [
            M::ColumnApproval,
            M::ColumnTool,
            M::ColumnState,
            M::ColumnRun,
        ],
    );
    for approval in list {
        table.push(vec![
            cell(text(approval, "id")?),
            vec![span(text(&approval["call"], "name")?, Role::Accent)],
            state(locale, text(approval, "status")?),
            vec![dim(shortId(text(approval, "runId")?))],
        ]);
    }
    Ok(table)
}
/// A Session snapshot: the Session, its Runs and the approvals it waits for.
pub fn snapshot(locale: &Locale, snapshot: &Value, limit: Option<usize>) -> Result<Text> {
    let mut detail = sessionDetail(locale, &snapshot["session"])?;
    detail.text(
        locale.t(M::ColumnMessages),
        items(snapshot, "messages")?.len().to_string(),
    );
    let mut shown = Text::default();
    shown.rows(detail.rows());
    let runs = runs(locale, items(snapshot, "runs")?)?;
    if runs.len() > 0 {
        shown.heading(locale.t(M::SectionRuns));
        shown.rows(runs.rows(limit));
    }
    let approvals = approvals(locale, items(snapshot, "approvals")?)?;
    if approvals.len() > 0 {
        shown.heading(locale.t(M::SectionApprovals));
        shown.rows(approvals.rows(limit));
    }
    Ok(shown)
}
/// The task memo of a Session's workspace: original words, summary, plan,
/// and the tasks with their state marks, open ones first.
pub fn taskMemo(locale: &Locale, memo: &Value) -> Text {
    let mut shown = Text::default();
    if !memo.is_object() {
        shown.row(vec![dim(locale.t(M::TaskMemoEmpty))]);
        return shown;
    }
    let revision = memo["revision"].to_string();
    shown.row(vec![
        span(locale.t(M::TaskMemoTitle), Role::Strong),
        dim(format!(
            "  {}",
            locale.t(M::TaskMemoRevision {
                revision: &revision
            })
        )),
    ]);
    let quotes = memo["quotes"].as_array().cloned().unwrap_or_default();
    if !quotes.is_empty() {
        shown.heading(locale.t(M::TaskMemoQuotes));
        for quote in &quotes {
            for line in quote["text"].as_str().unwrap_or_default().lines() {
                shown.row(vec![dim("│ "), plain(line.to_owned())]);
            }
            if quote["truncated"] == true {
                let message = quote["messageId"].as_str().unwrap_or_default();
                shown.row(vec![dim(locale.t(M::TaskMemoQuoteTruncated { message }))]);
            }
        }
    }
    for (key, heading) in [("summary", M::TaskMemoSummary), ("plan", M::TaskMemoPlan)] {
        if let Some(text) = memo[key].as_str().filter(|text| !text.is_empty()) {
            shown.heading(locale.t(heading));
            for line in text.lines() {
                shown.row(vec![plain(line.to_owned())]);
            }
        }
    }
    let tasks = memo["tasks"].as_array().cloned().unwrap_or_default();
    if !tasks.is_empty() {
        shown.heading(locale.t(M::TaskMemoTasks));
        let open = |task: &&Value| matches!(task["state"].as_str(), Some("pending" | "inProgress"));
        let ordered = tasks
            .iter()
            .filter(open)
            .chain(tasks.iter().filter(|task| !open(task)));
        for task in ordered {
            let (mark, role, state) = match task["state"].as_str().unwrap_or_default() {
                "inProgress" => ("◐", Role::Accent, M::TaskStateInProgress),
                "done" => ("●", Role::Dim, M::TaskStateDone),
                "dropped" => ("×", Role::Dim, M::TaskStateDropped),
                _ => ("○", Role::Plain, M::TaskStatePending),
            };
            let title = task["title"].as_str().unwrap_or_default().to_owned();
            shown.row(vec![
                span(format!("{mark} "), role),
                span(title, role),
                dim(format!("  {}", locale.t(state))),
            ]);
        }
    }
    shown
}
/// One Run, as a cancellation or a detached submission answers.
pub fn run(locale: &Locale, run: &Value) -> Result<Text> {
    let mut detail = Detail::default();
    detail.text(locale.t(M::ColumnRun), text(run, "id")?);
    detail.push(locale.t(M::ColumnState), state(locale, text(run, "state")?));
    detail.text(locale.t(M::ColumnCreated), date(text(run, "createdAt")?)?);
    let mut shown = Text::default();
    shown.rows(detail.rows());
    Ok(shown)
}
/// The end of a Run: the mark of its state, the Run and the state.
pub fn runEnded(locale: &Locale, run: &str, ended: &str) -> Text {
    let mut row = Row::new();
    if let Some((mark, role)) = crate::present::stateMark(ended) {
        row.extend([span(mark, role), plain(" ")]);
    }
    row.push(plain(locale.t(M::RunEnded {
        run,
        state: &locale.state(ended),
    })));
    let mut shown = Text::default();
    shown.row(row);
    shown
}
/// An approval that a Run waits for.
pub fn approvalPending(locale: &Locale, approval: &str) -> Text {
    let mut shown = Text::default();
    shown.row(vec![
        span("◐ ", Role::Accent),
        span(locale.t(M::ApprovalPending { approval }), Role::Strong),
    ]);
    shown
}
/// The Jobs of a Session as a table.
pub fn jobTable<'a>(locale: &Locale, jobs: impl IntoIterator<Item = &'a Value>) -> Result<Table> {
    let mut table = header(
        locale,
        [
            M::ColumnJob,
            M::ColumnKind,
            M::ColumnState,
            M::ColumnUpdated,
            M::ColumnWaiting,
        ],
    )
    .flexible(4);
    for job in jobs {
        table.push(vec![
            cell(text(job, "id")?),
            cell(text(job, "kind")?),
            state(locale, text(job, "state")?),
            vec![dim(date(text(job, "updatedAt")?)?)],
            match crate::effects::jobAdmission(job, locale)? {
                Some(waiting) => cell(waiting),
                None => Row::new(),
            },
        ]);
    }
    Ok(table)
}
/// The Jobs of a Session.
pub fn jobs(locale: &Locale, list: &Value, limit: Option<usize>) -> Result<Text> {
    Ok(listed(
        locale,
        jobTable(locale, items(list, "items")?)?,
        M::JobEmpty,
        limit,
    ))
}
/// The registered drivers.
pub fn drivers(locale: &Locale, catalog: &Value, limit: Option<usize>) -> Result<Text> {
    let mut table = header(
        locale,
        [
            M::ColumnDriver,
            M::ColumnVersion,
            M::ColumnProtocol,
            M::ColumnCapabilities,
        ],
    )
    .flexible(3);
    for driver in items(catalog, "items")? {
        table.push(vec![
            vec![span(text(driver, "id")?, Role::Strong)],
            cell(text(driver, "version")?),
            cell(text(driver, "protocol")?),
            cell(words(items(driver, "capabilities")?)),
        ]);
    }
    Ok(listed(locale, table, M::ListEmpty, limit))
}
fn words(values: &[Value]) -> String {
    values
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(", ")
}
/// The revisions of a configuration kind.
pub fn configurations(
    locale: &Locale,
    list: &Value,
    history: bool,
    limit: Option<usize>,
) -> Result<Text> {
    let mut table = if history {
        header(locale, [M::ColumnItem, M::ColumnRevision])
    } else {
        header(
            locale,
            [M::ColumnItem, M::ColumnRevision, M::ColumnRevisionCount],
        )
    };
    for revision in list
        .as_array()
        .ok_or_else(|| Failure::new("protocol.invalid", "Expected configuration list"))?
    {
        let number = crate::wire::number(revision, "revision")?.to_string();
        let mut row = vec![
            vec![span(text(revision, "id")?, Role::Strong)],
            cell(number.clone()),
        ];
        if !history {
            // Configurations start at revision 1 and publications always advance by one.
            row.push(cell(number));
        }
        table.push(row);
    }
    Ok(listed(locale, table, M::ListEmpty, limit))
}
/// A page of principals, keys, models, calls or recipes.
pub fn page(
    locale: &Locale,
    command: &CommandSpec,
    response: &Value,
    limit: Option<usize>,
) -> Result<Text> {
    let entries = items(response, "items")?;
    let table = match (command.noun, command.verb) {
        ("principal", _) => {
            let mut table = header(locale, [M::ColumnPrincipal, M::ColumnState, M::ColumnName]);
            for item in entries {
                table.push(vec![
                    vec![span(text(item, "id")?, Role::Strong)],
                    state(locale, text(item, "status")?),
                    cell(text(item, "name")?),
                ]);
            }
            table
        }
        ("key", _) => {
            let mut table = header(
                locale,
                [
                    M::ColumnKey,
                    M::ColumnState,
                    M::ColumnName,
                    M::ColumnExpires,
                ],
            );
            for item in entries {
                table.push(vec![
                    vec![span(text(item, "keyId")?, Role::Strong)],
                    state(locale, text(item, "status")?),
                    cell(text(item, "name")?),
                    match item["expiresAt"].as_str() {
                        Some(stamp) => vec![dim(date(stamp)?)],
                        None => none(locale),
                    },
                ]);
            }
            table
        }
        ("recipe", _) => {
            let mut table =
                header(locale, [M::ColumnRecipe, M::ColumnModels, M::ColumnTools]).flexible(2);
            for item in entries {
                table.push(vec![
                    vec![span(text(&item["recipe"], "id")?, Role::Strong)],
                    cell(words(items(item, "selectableModels")?)),
                    cell(words(items(item, "tools")?)),
                ]);
            }
            table
        }
        ("model", "list") => {
            let mut table = header(locale, [M::ColumnModel, M::ColumnCapabilities]);
            for item in entries {
                table.push(vec![
                    vec![span(text(item, "model")?, Role::Strong)],
                    cell(words(items(item, "capabilities")?)),
                ]);
            }
            table
        }
        ("call", _) => {
            let mut table = header(
                locale,
                [
                    M::ColumnCall,
                    M::ColumnState,
                    M::ColumnModel,
                    M::ColumnCreated,
                ],
            );
            for item in entries {
                table.push(vec![
                    cell(text(item, "id")?),
                    state(locale, text(item, "status")?),
                    cell(text(&item["model"]["route"], "id")?),
                    vec![dim(date(text(item, "createdAt")?)?)],
                ]);
            }
            table
        }
        _ => {
            let mut table = header(locale, [M::ColumnItem, M::ColumnDescription]).flexible(1);
            for item in entries {
                table.push(vec![
                    vec![span(text(item, "id")?, Role::Strong)],
                    cell(optionalText(item, "description")),
                ]);
            }
            table
        }
    };
    let mut shown = listed(locale, table, M::ListEmpty, limit);
    more(locale, &mut shown, response["next"].as_str());
    Ok(shown)
}
/// The mark of an attention kind: needs the person, went wrong, finished.
pub fn attentionMark(kind: &AttentionKind) -> (&'static str, Role) {
    match crate::workbench::model::priority(kind) {
        3 => ("◐", Role::Accent),
        2 => ("✗", Role::Bad),
        _ => ("✓", Role::Good),
    }
}
/// One attention item as a table row: kind, Session, reason, identity.
pub fn attentionCells(
    locale: &Locale,
    item: &armillaryProtocol::AttentionItem,
) -> Result<Vec<Row>> {
    let (mark, role) = attentionMark(&item.kind);
    let kind = crate::wire::name(&item.kind)?;
    Ok(vec![
        vec![
            span(mark, role),
            plain(format!(" {}", locale.t(M::AttentionKind { kind: &kind }))),
        ],
        match &item.subject.sessionId {
            Some(session) => cell(shortId(session)),
            None => none(locale),
        },
        cell(&item.reason),
        vec![dim(&item.id)],
    ])
}
fn attentionTable(locale: &Locale) -> Table {
    header(
        locale,
        [
            M::ColumnKind,
            M::ColumnSession,
            M::ColumnReason,
            M::ColumnItem,
        ],
    )
}
/// The attention items, those that need the person first, then the
/// sequence the list was read at.
pub fn attention(locale: &Locale, response: &Value, limit: Option<usize>) -> Result<Text> {
    let list: AttentionList = decode(response)?;
    let mut table = attentionTable(locale);
    for item in &list.items {
        table.push(attentionCells(locale, item)?);
    }
    let mut shown = listed(locale, table, M::AttentionClear, limit);
    more(locale, &mut shown, list.next.as_deref());
    shown.row(vec![dim(locale.t(M::AttentionCursor {
        cursor: &list.cursor,
    }))]);
    Ok(shown)
}
/// The worktrees of a workspace as a table: state, holder and what removal
/// would discard.
pub fn worktreeTable(locale: &Locale, views: &[armillaryProtocol::WorktreeView]) -> Table {
    let mut table = header(
        locale,
        [
            M::ColumnWorktree,
            M::ColumnName,
            M::ColumnBranch,
            M::ColumnState,
            M::ColumnHolder,
            M::ColumnChanges,
        ],
    );
    for view in views {
        let ready = view.state == WorktreeState::Ready;
        let (mark, role) = match view.state {
            WorktreeState::Ready => ("●", Role::Good),
            WorktreeState::Failed => ("✗", Role::Bad),
            WorktreeState::Removed => ("○", Role::Dim),
            WorktreeState::Creating | WorktreeState::Removing => ("◌", Role::Dim),
        };
        table.push(vec![
            cell(&view.id),
            vec![span(&view.name, Role::Strong)],
            cell(&view.branch),
            vec![
                span(mark, role),
                plain(format!(" {}", crate::worktrees::state(locale, &view.state))),
            ],
            match (&view.sessionId, ready) {
                (Some(session), true) => cell(shortId(session)),
                (None, true) => vec![dim(locale.t(M::WorktreeFree))],
                _ => Row::new(),
            },
            match (&view.error, ready) {
                (Some(error), _) => vec![span(error, Role::Bad)],
                (None, true) => cell(crate::worktrees::changes(locale, view)),
                (None, false) => Row::new(),
            },
        ]);
    }
    table
}
/// The worktrees of a workspace.
pub fn worktrees(locale: &Locale, response: &Value, limit: Option<usize>) -> Result<Text> {
    let list: WorktreeList = decode(response)?;
    Ok(listed(
        locale,
        worktreeTable(locale, &list.items),
        M::WorktreeNone,
        limit,
    ))
}
pub fn history(locale: &Locale, value: &Value) -> Result<Text> {
    let page: armillaryProtocol::SessionHistoryPage = decode(value)?;
    let mut table = header(
        locale,
        [M::HistoryOrdinal, M::HistoryRole, M::HistoryPreview],
    );
    for item in page.items {
        table.push(vec![
            cell(item.ordinal),
            cell(item.role),
            cell(item.preview),
        ]);
    }
    let mut shown = listed(locale, table, M::HistoryEmpty, None);
    if let Some(before) = page.before {
        shown.row(vec![dim(locale.t(M::HistoryNext { before: &before }))]);
    }
    Ok(shown)
}

/// A document the person edits and publishes, as the JSON it is.
pub fn document(value: &Value) -> Text {
    Text::lines(&pretty(value))
}

/// The view of a response that a command returns for the dispatcher to show.
pub fn response(
    locale: &Locale,
    command: &CommandSpec,
    value: &Value,
    limit: Option<usize>,
) -> Result<Text> {
    Ok(match (command.noun, command.verb) {
        ("session", "list") => sessions(locale, value, limit)?,
        ("session", "get") => snapshot(locale, value, limit)?,
        ("session", "tasks") => taskMemo(locale, value),
        ("session", "history") => history(locale, value)?,
        ("session", "pause" | "resume" | "close" | "rename" | "tag" | "move") => {
            session(locale, value)?
        }
        ("run", _) | ("session", "compact") | ("workflow", "start") => run(locale, value)?,
        ("driver", "list") => drivers(locale, value, limit)?,
        ("config", "get" | "publish") => document(value),
        _ => crate::present::record(value),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn shown(text: &Text) -> Vec<String> {
        text.rows
            .iter()
            .map(|row| row.iter().map(|span| span.text.as_str()).collect())
            .collect()
    }
    fn sessionValue(id: &str, state: &str) -> Value {
        json!({"id":id,"state":state,"recipe":{"id":"local","revision":2},"workspaceId":"项目","createdAt":"2026-12-05T23:54:29.327Z","cursor":"1","lifetime":"persistent","activity":"idle"})
    }
    #[test]
    fn sessionsAreATableWithShortIdentifiersInEveryLanguage() {
        for language in ["en", "zh-Hans", "la"] {
            let locale = Locale::new(language);
            let mut held = sessionValue("7c3576dc-4aec-48f1-8926-69c8a2021c88", "active");
            held["worktree"] = json!({"id":"w","name":"fix","branch":"armillary/fix"});
            let list = json!([
                held,
                sessionValue("140d76f7-7ba5-4170-91a1-92c8d51c16c2", "closed")
            ]);
            let rows = shown(&sessions(&locale, &list, None).unwrap());
            assert_eq!(rows.len(), 5, "{rows:?}");
            assert!(rows[0].starts_with(&locale.t(M::ColumnSession)));
            assert!(rows[1].starts_with("7c3576dc  ●") && rows[1].contains("fix · armillary/fix"));
            assert!(
                rows[1].split_whitespace().any(|column| column == "local")
                    && rows[1].ends_with("2026-12-05 23:54 UTC")
            );
            assert!(rows[2].starts_with("140d76f7  ○"), "{rows:?}");
            assert_eq!(rows[4], locale.t(M::ListTotal { total: "2" }));
            let empty = shown(&sessions(&locale, &json!([]), None).unwrap());
            assert_eq!(empty, [locale.t(M::ListEmpty)]);
        }
    }
    #[test]
    fn aSnapshotShowsTheSessionItsRunsAndPendingApprovals() {
        let locale = Locale::new("en");
        let id = "7c3576dc-4aec-48f1-8926-69c8a2021c88";
        let snapshot = json!({"session":sessionValue(id,"active"),"cursor":"3","messages":[{},{}],
            "runs":[{"id":"626ba4e6-dab5-4579-8bb4-db1443be7249","sessionId":id,"state":"awaitingPermission","createdAt":"2026-12-05T23:54:31.103Z"}],
            "approvals":[{"id":"approval-1","sessionId":id,"runId":"626ba4e6-dab5-4579-8bb4-db1443be7249","call":{"id":"c","name":"Read","arguments":{}},"status":"pending"}]});
        let rows = shown(&super::snapshot(&locale, &snapshot, None).unwrap());
        assert!(rows[0].ends_with(id), "{rows:?}");
        assert!(rows.iter().any(|row| row == "Runs"));
        assert!(
            rows.iter()
                .any(|row| row.starts_with("626ba4e6-dab5-4579-8bb4-db1443be7249  ◐"))
        );
        assert!(rows.iter().any(|row| row == "Pending Approvals"));
        assert!(rows.iter().any(|row| row.starts_with("approval-1  Read")));
        // A response that lacks a required field is a protocol fault, not an empty cell.
        assert_eq!(
            super::snapshot(&locale, &json!({"session":{}}), None)
                .unwrap_err()
                .code,
            "protocol.invalid"
        );
    }
    #[test]
    fn aCommandWithoutAViewShowsFieldsAndAConfigurationShowsItsDocument() {
        let locale = Locale::new("en");
        let find = crate::app::commands::find;
        let nodes = response(
            &locale,
            find("workflow", "nodes").unwrap(),
            &json!({"items":[{"id":"n@1"}]}),
            None,
        )
        .unwrap();
        assert_eq!(shown(&nodes), ["items", "  -", "    id  n@1"]);
        let document = response(
            &locale,
            find("config", "get").unwrap(),
            &json!({"id":"a","revision":1}),
            None,
        )
        .unwrap();
        assert_eq!(
            shown(&document).join("\n"),
            "{\n  \"id\": \"a\",\n  \"revision\": 1\n}"
        );
    }
}
