//! Views of what the Host answers: tables for lists, label and value rows
//! for single objects. A view reads a response that its boundary has
//! validated and returns rows; it writes nothing.
use crate::{
    App::Commands::CommandSpec,
    Locale,
    Messages::Message as M,
    Present::{Detail, Dim, Plain, Role, Row, ShortId, Span, State, Table, Text},
    Transport::{Failure, Result},
    Wire::{Decode, Items, OptionalText, Pretty, Text},
};
pub mod Resources;
use ArmillaryProtocol::{AttentionKind, AttentionList, WorktreeList, WorktreeState};
use serde_json::Value;

fn Cell(Text: impl AsRef<str>) -> Row {
    vec![Plain(Text)]
}
fn Header<const Count: usize>(Locale: &Locale, Labels: [M<'static>; Count]) -> Table {
    Table::New(Labels.map(|Label| Locale.T(Label)))
}
/// A date as lists and details show it.
fn Date(Stamp: &str) -> Result<String> {
    crate::FormatDate(Stamp).map_err(|Error| Failure::New("Protocol.Invalid", Error))
}
fn EmptyValue(Locale: &Locale) -> Row {
    vec![Dim(Locale.T(M::ValueNone))]
}
/// A versioned reference as `id@revision`.
pub(crate) fn Reference(Value: &Value) -> Result<String> {
    Ok(format!(
        "{}@{}",
        Text(Value, "Id")?,
        crate::Wire::Number(Value, "Revision")?
    ))
}
/// A table with its count, or the text that says it is empty.
fn Listed(Locale: &Locale, Table: Table, Empty: M<'_>, Limit: Option<usize>) -> Text {
    let mut Shown = Text::default();
    if Table.Len() == 0 {
        Shown.Row(vec![Dim(Locale.T(Empty))]);
        return Shown;
    }
    Shown.Rows(Table.Rows(Limit));
    Shown.Summary(Locale.T(M::ListTotal {
        Total: &Table.Len().to_string(),
    }));
    Shown
}
/// The cursor of the next page, when the Host says there is one.
fn More(Locale: &Locale, Shown: &mut Text, Next: Option<&str>) {
    if let Some(After) = Next {
        Shown.Row(vec![Dim(Locale.T(M::ListNext { After }))]);
    }
}
fn Worktree(Locale: &Locale, Session: &Value) -> Result<Row> {
    Ok(match Session.get("Worktree") {
        Some(Worktree) => vec![
            Plain(Text(Worktree, "Name")?),
            Dim(format!(" · {}", Text(Worktree, "Branch")?)),
        ],
        None => EmptyValue(Locale),
    })
}

/// A Session by its short identifier, with its name and tags.
fn Titled(Session: &Value) -> Result<Row> {
    let mut Row = vec![Span(ShortId(Text(Session, "Id")?), Role::Strong)];
    if let Some(Name) = Session["Name"].as_str() {
        Row.push(Plain(format!("  {Name}")));
    }
    for Tag in Session["Tags"].as_array().into_iter().flatten() {
        Row.push(Dim(format!(" #{}", crate::Present::OptionalText(Tag))));
    }
    Ok(Row)
}

/// The Sessions of a Host as a table.
pub fn SessionTable<'a>(
    Locale: &Locale,
    Sessions: impl IntoIterator<Item = &'a Value>,
) -> Result<Table> {
    SessionTableMarked(
        Locale,
        Sessions.into_iter().map(|Session| (Session, None, None)),
    )
}
/// The Sessions of a Host as a table, each led by its mark when it has one,
/// its Recipe in the Recipe's colour when one is known.
pub fn SessionTableMarked<'a>(
    Locale: &Locale,
    Sessions: impl IntoIterator<Item = (&'a Value, Option<Span>, Option<[u8; 3]>)>,
) -> Result<Table> {
    let mut Table = Header(
        Locale,
        [
            M::ColumnSession,
            M::ColumnState,
            M::ColumnWorkspace,
            M::ColumnWorktree,
            M::ColumnRecipe,
            M::ColumnCreated,
        ],
    );
    for (Session, Mark, Colour) in Sessions {
        let mut Title = Titled(Session)?;
        if let Some(Mark) = Mark {
            Title.splice(0..0, [Mark, Plain(" ")]);
        }
        Table.Push(vec![
            Title,
            State(Locale, Text(Session, "State")?),
            Cell(&Place(Session)?),
            Worktree(Locale, Session)?,
            match Colour {
                Some(Colour) => vec![Span(Text(&Session["Recipe"], "Id")?, Role::Colour(Colour))],
                None => Cell(Text(&Session["Recipe"], "Id")?),
            },
            vec![Dim(Date(Text(Session, "CreatedAt")?)?)],
        ]);
    }
    Ok(Table)
}
/// The Sessions of a Host.
pub fn Sessions(Locale: &Locale, List: &Value, Limit: Option<usize>) -> Result<Text> {
    let Sessions = List
        .as_array()
        .ok_or_else(|| Failure::New("Protocol.Invalid", "Expected session list"))?;
    Ok(Listed(
        Locale,
        SessionTable(Locale, Sessions)?,
        M::ListEmpty,
        Limit,
    ))
}
/// Where a Session works: a folder of a device, or a workspace of the Host.
pub(crate) fn Place(Session: &Value) -> Result<String> {
    Ok(match Session.get("Folder") {
        Some(Place) => {
            let Folder = &Place["Folder"];
            format!("{} · {}", Text(Folder, "Device")?, Text(Folder, "Path")?)
        }
        None => Text(Session, "WorkspaceId")?.to_owned(),
    })
}
fn SessionDetail(Locale: &Locale, Session: &Value) -> Result<Detail> {
    let mut Detail = Detail::default();
    Detail.Push(
        Locale.T(M::ColumnSession),
        vec![Span(Text(Session, "Id")?, Role::Strong)],
    );
    let mut Status = State(Locale, Text(Session, "State")?);
    Status.push(Dim(format!(
        " · {}",
        Locale.State(Text(Session, "Activity")?)
    )));
    Detail.Push(Locale.T(M::ColumnState), Status);
    if let Some(Name) = Session["Name"].as_str() {
        Detail.Text(Locale.T(M::ColumnName), Name);
    }
    if let Some(Tags) = Session["Tags"].as_array() {
        Detail.Text(Locale.T(M::SessionTags), Words(Tags));
    }
    Detail.Text(Locale.T(M::ColumnRecipe), Text(&Session["Recipe"], "Id")?);
    if let Some(Model) = Session.get("Model") {
        Detail.Text(Locale.T(M::ColumnModel), Reference(Model)?);
    }
    Detail.Text(Locale.T(M::ColumnWorkspace), Place(Session)?);
    if Session.get("Worktree").is_some() {
        Detail.Push(Locale.T(M::ColumnWorktree), Worktree(Locale, Session)?);
    }
    Detail.Text(
        Locale.T(M::ColumnCreated),
        Date(Text(Session, "CreatedAt")?)?,
    );
    Ok(Detail)
}
/// One Session, as a lifecycle command answers.
pub fn Session(Locale: &Locale, Session: &Value) -> Result<Text> {
    let mut Shown = Text::default();
    Shown.Rows(SessionDetail(Locale, Session)?.Rows());
    Ok(Shown)
}
fn Runs(Locale: &Locale, List: &[Value]) -> Result<Table> {
    let mut Table = Header(Locale, [M::ColumnRun, M::ColumnState, M::ColumnCreated]);
    for Run in List {
        Table.Push(vec![
            Cell(Text(Run, "Id")?),
            State(Locale, Text(Run, "State")?),
            vec![Dim(Date(Text(Run, "CreatedAt")?)?)],
        ]);
    }
    Ok(Table)
}
/// The approvals a Session waits for, with the ID a decision takes.
pub fn Approvals(Locale: &Locale, List: &[Value]) -> Result<Table> {
    let mut Table = Header(
        Locale,
        [
            M::ColumnApproval,
            M::ColumnTool,
            M::ColumnState,
            M::ColumnRun,
        ],
    );
    for Approval in List {
        Table.Push(vec![
            Cell(Text(Approval, "Id")?),
            vec![Span(Text(&Approval["Call"], "Name")?, Role::Accent)],
            State(Locale, Text(Approval, "Status")?),
            vec![Dim(ShortId(Text(Approval, "RunId")?))],
        ]);
    }
    Ok(Table)
}
/// A Session snapshot: the Session, its Runs and the approvals it waits for.
pub fn Snapshot(Locale: &Locale, Snapshot: &Value, Limit: Option<usize>) -> Result<Text> {
    let mut Detail = SessionDetail(Locale, &Snapshot["Session"])?;
    Detail.Text(
        Locale.T(M::ColumnMessages),
        Items(Snapshot, "Messages")?.len().to_string(),
    );
    let mut Shown = Text::default();
    Shown.Rows(Detail.Rows());
    let Runs = Runs(Locale, Items(Snapshot, "Runs")?)?;
    if Runs.Len() > 0 {
        Shown.Heading(Locale.T(M::SectionRuns));
        Shown.Rows(Runs.Rows(Limit));
    }
    let Approvals = Approvals(Locale, Items(Snapshot, "Approvals")?)?;
    if Approvals.Len() > 0 {
        Shown.Heading(Locale.T(M::SectionApprovals));
        Shown.Rows(Approvals.Rows(Limit));
    }
    Ok(Shown)
}
/// The task memo of a Session's workspace: original words, summary, plan,
/// and the tasks with their state marks, open ones first.
pub fn TaskMemo(Locale: &Locale, Memo: &Value) -> Text {
    let mut Shown = Text::default();
    if !Memo.is_object() {
        Shown.Row(vec![Dim(Locale.T(M::TaskMemoEmpty))]);
        return Shown;
    }
    let Revision = Memo["Revision"].to_string();
    Shown.Row(vec![
        Span(Locale.T(M::TaskMemoTitle), Role::Strong),
        Dim(format!(
            "  {}",
            Locale.T(M::TaskMemoRevision {
                Revision: &Revision
            })
        )),
    ]);
    let Quotes = Memo["Quotes"]
        .as_array()
        .map_or_else(Default::default, Clone::clone);
    if !Quotes.is_empty() {
        Shown.Heading(Locale.T(M::TaskMemoQuotes));
        for Quote in &Quotes {
            for Line in crate::Present::OptionalText(&Quote["Text"]).lines() {
                Shown.Row(vec![Dim("│ "), Plain(Line)]);
            }
            if Quote["Truncated"] == true {
                let Message = crate::Present::OptionalText(&Quote["MessageId"]);
                Shown.Row(vec![Dim(Locale.T(M::TaskMemoQuoteTruncated { Message }))]);
            }
        }
    }
    for (Key, Heading) in [("Summary", M::TaskMemoSummary), ("Plan", M::TaskMemoPlan)] {
        if let Some(Text) = Memo[Key].as_str().filter(|Text| !Text.is_empty()) {
            Shown.Heading(Locale.T(Heading));
            for Line in Text.lines() {
                Shown.Row(vec![Plain(Line)]);
            }
        }
    }
    let Tasks = Memo["Tasks"]
        .as_array()
        .map_or_else(Default::default, Clone::clone);
    if !Tasks.is_empty() {
        Shown.Heading(Locale.T(M::TaskMemoTasks));
        let Open = |Task: &&Value| matches!(Task["State"].as_str(), Some("Pending" | "InProgress"));
        let Ordered = Tasks
            .iter()
            .filter(Open)
            .chain(Tasks.iter().filter(|Task| !Open(Task)));
        for Task in Ordered {
            let (Mark, Role, State) = match crate::Present::OptionalText(&Task["State"]) {
                "InProgress" => ("◐", Role::Accent, M::TaskStateInProgress),
                "Done" => ("●", Role::Dim, M::TaskStateDone),
                "Dropped" => ("×", Role::Dim, M::TaskStateDropped),
                _ => ("○", Role::Plain, M::TaskStatePending),
            };
            let Title = crate::Present::OptionalText(&Task["Title"]).to_owned();
            Shown.Row(vec![
                Span(format!("{Mark} "), Role),
                Span(Title, Role),
                Dim(format!("  {}", Locale.T(State))),
            ]);
        }
    }
    Shown
}
/// One Run, as a cancellation or a detached submission answers.
pub fn Run(Locale: &Locale, Run: &Value) -> Result<Text> {
    let mut Detail = Detail::default();
    Detail.Text(Locale.T(M::ColumnRun), Text(Run, "Id")?);
    Detail.Push(Locale.T(M::ColumnState), State(Locale, Text(Run, "State")?));
    Detail.Text(Locale.T(M::ColumnCreated), Date(Text(Run, "CreatedAt")?)?);
    let mut Shown = Text::default();
    Shown.Rows(Detail.Rows());
    Ok(Shown)
}
/// The end of a Run: the mark of its state, the Run and the state.
pub fn RunEnded(Locale: &Locale, Run: &str, Ended: &str) -> Text {
    let mut Row = Row::new();
    if let Some((Mark, Role)) = crate::Present::StateMark(Ended) {
        Row.extend([Span(Mark, Role), Plain(" ")]);
    }
    Row.push(Plain(Locale.T(M::RunEnded {
        Run,
        State: &Locale.State(Ended),
    })));
    let mut Shown = Text::default();
    Shown.Row(Row);
    Shown
}
/// An approval that a Run waits for.
pub fn ApprovalPending(Locale: &Locale, Approval: &str) -> Text {
    let mut Shown = Text::default();
    Shown.Row(vec![
        Span("◐ ", Role::Accent),
        Span(Locale.T(M::ApprovalPending { Approval }), Role::Strong),
    ]);
    Shown
}
/// The Jobs of a Session as a table.
pub fn JobTable<'a>(Locale: &Locale, Jobs: impl IntoIterator<Item = &'a Value>) -> Result<Table> {
    let mut Table = Header(
        Locale,
        [
            M::ColumnJob,
            M::ColumnKind,
            M::ColumnState,
            M::ColumnUpdated,
            M::ColumnWaiting,
        ],
    )
    .Flexible(4);
    for Job in Jobs {
        Table.Push(vec![
            Cell(Text(Job, "Id")?),
            Cell(Text(Job, "Kind")?),
            State(Locale, Text(Job, "State")?),
            vec![Dim(Date(Text(Job, "UpdatedAt")?)?)],
            match crate::Effects::JobAdmission(Job, Locale)? {
                Some(Waiting) => Cell(Waiting),
                None => Row::new(),
            },
        ]);
    }
    Ok(Table)
}
/// The Jobs of a Session.
pub fn Jobs(Locale: &Locale, List: &Value, Limit: Option<usize>) -> Result<Text> {
    Ok(Listed(
        Locale,
        JobTable(Locale, Items(List, "Items")?)?,
        M::JobEmpty,
        Limit,
    ))
}
/// The registered drivers.
pub fn Drivers(Locale: &Locale, Catalog: &Value, Limit: Option<usize>) -> Result<Text> {
    let mut Table = Header(
        Locale,
        [
            M::ColumnDriver,
            M::ColumnVersion,
            M::ColumnProtocol,
            M::ColumnCapabilities,
        ],
    )
    .Flexible(3);
    for Driver in Items(Catalog, "Items")? {
        Table.Push(vec![
            vec![Span(Text(Driver, "Id")?, Role::Strong)],
            Cell(Text(Driver, "Version")?),
            Cell(Text(Driver, "Protocol")?),
            Cell(Words(Items(Driver, "Capabilities")?)),
        ]);
    }
    Ok(Listed(Locale, Table, M::ListEmpty, Limit))
}
fn Words(Values: &[Value]) -> String {
    Values
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(", ")
}
/// The revisions of a configuration kind.
pub fn Configurations(
    Locale: &Locale,
    List: &Value,
    History: bool,
    Limit: Option<usize>,
) -> Result<Text> {
    let mut Table = if History {
        Header(Locale, [M::ColumnItem, M::ColumnRevision])
    } else {
        Header(
            Locale,
            [M::ColumnItem, M::ColumnRevision, M::ColumnRevisionCount],
        )
    };
    for Revision in List
        .as_array()
        .ok_or_else(|| Failure::New("Protocol.Invalid", "Expected configuration list"))?
    {
        let Number = crate::Wire::Number(Revision, "Revision")?.to_string();
        // An instance is shown by its name, with the ID that references use after it.
        let Id = Text(Revision, "Id")?;
        let Item = match Revision["DisplayName"].as_str() {
            Some(Name) => vec![Span(Name, Role::Strong), Span(format!(" {Id}"), Role::Dim)],
            None => vec![Span(Id, Role::Strong)],
        };
        let mut Row = vec![Item, Cell(Number.clone())];
        if !History {
            // Configurations start at revision 1 and publications always advance by one.
            Row.push(Cell(Number));
        }
        Table.Push(Row);
    }
    Ok(Listed(Locale, Table, M::ListEmpty, Limit))
}
/// A page of principals, keys, models, calls or recipes.
pub fn Page(
    Locale: &Locale,
    Command: &CommandSpec,
    Response: &Value,
    Limit: Option<usize>,
) -> Result<Text> {
    let Entries = Items(Response, "Items")?;
    let Table = match (Command.Noun, Command.Verb) {
        ("Principal", _) => {
            let mut Table = Header(Locale, [M::ColumnPrincipal, M::ColumnState, M::ColumnName]);
            for Item in Entries {
                Table.Push(vec![
                    vec![Span(Text(Item, "Id")?, Role::Strong)],
                    State(Locale, Text(Item, "Status")?),
                    Cell(Text(Item, "Name")?),
                ]);
            }
            Table
        }
        ("Key", _) => {
            let mut Table = Header(
                Locale,
                [
                    M::ColumnKey,
                    M::ColumnState,
                    M::ColumnName,
                    M::ColumnExpires,
                ],
            );
            for Item in Entries {
                Table.Push(vec![
                    vec![Span(Text(Item, "KeyId")?, Role::Strong)],
                    State(Locale, Text(Item, "Status")?),
                    Cell(Text(Item, "Name")?),
                    match Item["ExpiresAt"].as_str() {
                        Some(Stamp) => vec![Dim(Date(Stamp)?)],
                        None => EmptyValue(Locale),
                    },
                ]);
            }
            Table
        }
        ("Recipe", _) => {
            let mut Table = Header(
                Locale,
                [
                    M::ColumnRecipe,
                    M::ColumnDescription,
                    M::ColumnModels,
                    M::ColumnTools,
                ],
            )
            .Flexible(1);
            for Item in Entries {
                let Display = &Item["Display"];
                let Mark = Display["Color"]
                    .as_str()
                    .and_then(crate::Present::HexColour)
                    .map_or(Role::Dim, Role::Colour);
                Table.Push(vec![
                    vec![
                        Span("● ", Mark),
                        Span(Text(&Item["Recipe"], "Id")?, Role::Strong),
                    ],
                    match Display["Description"].as_str() {
                        Some(Description) => Cell(Description),
                        None => EmptyValue(Locale),
                    },
                    Cell(Words(Items(Item, "SelectableModels")?)),
                    Cell(Items(Item, "Tools")?.len().to_string()),
                ]);
            }
            Table
        }
        ("Model", "List") => {
            let mut Table = Header(Locale, [M::ColumnModel, M::ColumnCapabilities]);
            for Item in Entries {
                Table.Push(vec![
                    vec![Span(Text(Item, "Model")?, Role::Strong)],
                    Cell(Words(Items(Item, "Capabilities")?)),
                ]);
            }
            Table
        }
        ("Call", _) => {
            let mut Table = Header(
                Locale,
                [
                    M::ColumnCall,
                    M::ColumnState,
                    M::ColumnModel,
                    M::ColumnCreated,
                ],
            );
            for Item in Entries {
                Table.Push(vec![
                    Cell(Text(Item, "Id")?),
                    State(Locale, Text(Item, "Status")?),
                    Cell(Text(&Item["Model"]["Route"], "Id")?),
                    vec![Dim(Date(Text(Item, "CreatedAt")?)?)],
                ]);
            }
            Table
        }
        _ => {
            let mut Table = Header(Locale, [M::ColumnItem, M::ColumnDescription]).Flexible(1);
            for Item in Entries {
                Table.Push(vec![
                    vec![Span(Text(Item, "Id")?, Role::Strong)],
                    Cell(OptionalText(Item, "Description")),
                ]);
            }
            Table
        }
    };
    let mut Shown = Listed(Locale, Table, M::ListEmpty, Limit);
    More(Locale, &mut Shown, Response["Next"].as_str());
    Ok(Shown)
}
/// The mark of an attention kind: needs the person, went wrong, finished.
pub fn AttentionMark(Kind: &AttentionKind) -> (&'static str, Role) {
    match crate::Workbench::Model::Priority(Kind) {
        3 => ("◐", Role::Accent),
        2 => ("✗", Role::Bad),
        _ => ("✓", Role::Good),
    }
}
/// One attention item as a table row: kind, Session, reason, identity.
pub fn AttentionCells(
    Locale: &Locale,
    Item: &ArmillaryProtocol::AttentionItem,
) -> Result<Vec<Row>> {
    let (Mark, Role) = AttentionMark(&Item.Kind);
    let Kind = crate::Wire::Name(&Item.Kind)?;
    Ok(vec![
        vec![
            Span(Mark, Role),
            Plain(format!(" {}", Locale.T(M::AttentionKind { Kind: &Kind }))),
        ],
        match &Item.Subject.SessionId {
            Some(Session) => Cell(ShortId(Session)),
            None => EmptyValue(Locale),
        },
        Cell(&Item.Reason),
        vec![Dim(&Item.Id)],
    ])
}
fn AttentionTable(Locale: &Locale) -> Table {
    Header(
        Locale,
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
pub fn Attention(Locale: &Locale, Response: &Value, Limit: Option<usize>) -> Result<Text> {
    let List: AttentionList = Decode(Response)?;
    let mut Table = AttentionTable(Locale);
    for Item in &List.Items {
        Table.Push(AttentionCells(Locale, Item)?);
    }
    let mut Shown = Listed(Locale, Table, M::AttentionClear, Limit);
    More(Locale, &mut Shown, List.Next.as_deref());
    Shown.Row(vec![Dim(Locale.T(M::AttentionCursor {
        Cursor: &List.Cursor,
    }))]);
    Ok(Shown)
}
/// The worktrees of a workspace as a table: state, holder and what removal
/// would discard.
pub fn WorktreeTable(Locale: &Locale, Views: &[ArmillaryProtocol::WorktreeView]) -> Table {
    let mut Table = Header(
        Locale,
        [
            M::ColumnWorktree,
            M::ColumnName,
            M::ColumnBranch,
            M::ColumnState,
            M::ColumnHolder,
            M::ColumnChanges,
        ],
    );
    for View in Views {
        let Ready = View.State == WorktreeState::Ready;
        let (Mark, Role) = match View.State {
            WorktreeState::Ready => ("●", Role::Good),
            WorktreeState::Failed => ("✗", Role::Bad),
            WorktreeState::Removed => ("○", Role::Dim),
            WorktreeState::Creating | WorktreeState::Removing => ("◌", Role::Dim),
        };
        Table.Push(vec![
            Cell(&View.Id),
            vec![Span(&View.Name, Role::Strong)],
            Cell(&View.Branch),
            vec![
                Span(Mark, Role),
                Plain(format!(" {}", crate::Worktrees::State(Locale, &View.State))),
            ],
            match (&View.SessionId, Ready) {
                (Some(Session), true) => Cell(ShortId(Session)),
                (None, true) => vec![Dim(Locale.T(M::WorktreeFree))],
                _ => Row::new(),
            },
            match (&View.Error, Ready) {
                (Some(Error), _) => vec![Span(Error, Role::Bad)],
                (None, true) => Cell(crate::Worktrees::Changes(Locale, View)),
                (None, false) => Row::new(),
            },
        ]);
    }
    Table
}
/// The worktrees of a workspace.
pub fn Worktrees(Locale: &Locale, Response: &Value, Limit: Option<usize>) -> Result<Text> {
    let List: WorktreeList = Decode(Response)?;
    Ok(Listed(
        Locale,
        WorktreeTable(Locale, &List.Items),
        M::WorktreeNone,
        Limit,
    ))
}
pub fn History(Locale: &Locale, Value: &Value) -> Result<Text> {
    let Page: ArmillaryProtocol::SessionHistoryPage = Decode(Value)?;
    let mut Table = Header(
        Locale,
        [M::HistoryOrdinal, M::HistoryRole, M::HistoryPreview],
    );
    for Item in Page.Items {
        Table.Push(vec![
            Cell(Item.Ordinal),
            Cell(Item.Role),
            Cell(Item.Preview),
        ]);
    }
    let mut Shown = Listed(Locale, Table, M::HistoryEmpty, None);
    if let Some(Before) = Page.Before {
        Shown.Row(vec![Dim(Locale.T(M::HistoryNext { Before: &Before }))]);
    }
    Ok(Shown)
}

/// A document the person edits and publishes, as the JSON it is.
pub fn Document(Value: &Value) -> Text {
    Text::Lines(&Pretty(Value))
}

/// The view of a response that a command returns for the dispatcher to show.
pub fn Response(
    Locale: &Locale,
    Command: &CommandSpec,
    Value: &Value,
    Limit: Option<usize>,
) -> Result<Text> {
    Ok(match (Command.Noun, Command.Verb) {
        ("Session", "List") => Sessions(Locale, Value, Limit)?,
        ("Session", "Get") => Snapshot(Locale, Value, Limit)?,
        ("Session", "Tasks") => TaskMemo(Locale, Value),
        ("Session", "History") => History(Locale, Value)?,
        ("Session", "Pause" | "Resume" | "Close" | "Rename" | "Tag" | "Move") => {
            Session(Locale, Value)?
        }
        ("Run", _) | ("Session", "Compact") | ("Workflow", "Start") => Run(Locale, Value)?,
        ("Driver", "List") => Drivers(Locale, Value, Limit)?,
        ("Config", "Get" | "Publish") => Document(Value),
        _ => crate::Present::Record(Value),
    })
}

pub(crate) fn HandoffState(State: &str) -> M<'static> {
    match State {
        "Ready" => M::StateIdle,
        "Busy" => M::DevicePhoneBusy,
        "Paused" => M::HandoffPaused,
        "Human" => M::HandoffHuman,
        "Local" => M::HandoffLocal,
        "Review" => M::HandoffReview,
        "Returned" => M::HandoffReturned,
        _ => M::HandoffLost,
    }
}

pub(crate) fn PhoneReview(Locale: &Locale, View: &ArmillaryProtocol::PhoneReview) -> Vec<String> {
    let mut Lines = Vec::new();
    let mut Add = |Label: M<'static>, Value: Option<&str>| {
        let Value = Value.map_or_else(|| Locale.T(M::ReviewMissing), str::to_owned);
        Lines.push(format!("{}  {Value}", Locale.T(Label)));
    };
    Add(M::ReviewId, Some(&View.ReviewId));
    match View.Kind.as_str() {
        "OpenChat" | "SendMessage" => {
            Add(M::ReviewAccount, View.Account.as_deref());
            Add(M::ReviewRecipient, View.Recipient.as_deref());
            Add(M::ReviewContactId, View.ContactId.as_deref());
            if View.Kind == "SendMessage" {
                Add(M::ReviewBody, View.Body.as_deref());
            }
            Lines.push(Locale.T(if View.Kind == "OpenChat" {
                M::PhoneOpenChat
            } else {
                M::PhoneSendMessage
            }));
        }
        "Checkout" | "Bill" => {
            if View.Kind == "Checkout" {
                Add(M::ReviewMerchant, View.Merchant.as_deref());
                Add(M::ReviewItems, View.Items.as_deref());
                Add(M::ReviewDiscount, View.Discount.as_deref());
                Add(M::ReviewDelivery, View.Delivery.as_deref());
                Add(M::ReviewAddressTail, View.AddressTail.as_deref());
            } else {
                Add(M::ReviewInstitution, View.Institution.as_deref());
                Add(M::ReviewAccountTail, View.AccountTail.as_deref());
                Add(M::ReviewPeriod, View.Period.as_deref());
            }
            Add(M::ReviewAmount, View.Amount.as_deref());
            Lines.push(Locale.T(M::ReviewManual));
        }
        _ => {}
    }
    Lines
}

pub(crate) fn PhoneApp(Locale: &Locale, App: &ArmillaryProtocol::PhoneApplication) -> String {
    use ArmillaryProtocol::PhoneAction::*;
    let Actions = App
        .Actions
        .iter()
        .map(|Action| {
            Locale.T(match Action {
                Launch => M::PhoneLaunch,
                Observe => M::PhoneObserve,
                Tap => M::PhoneTap,
                Swipe => M::PhoneSwipe,
                Input => M::PhoneInput,
                Key => M::PhoneKey,
                Screenshot => M::PhoneScreenshot,
                OpenChat => M::PhoneOpenChat,
                SendMessage => M::PhoneSendMessage,
                Checkout => M::PhoneCheckout,
                Bill => M::PhoneBill,
            })
        })
        .collect::<Vec<_>>();
    format!("{} · {}", App.Package, Actions.join(" / "))
}

#[cfg(test)]
mod Tests {
    use super::*;
    use serde_json::json;
    fn Shown(Text: &Text) -> Vec<String> {
        Text.Rows
            .iter()
            .map(|Row| Row.iter().map(|Span| Span.Text.as_str()).collect())
            .collect()
    }
    fn SessionValue(Id: &str, State: &str) -> Value {
        json!({"Id":Id,"State":State,"Recipe":{"Id":"local","Revision":2},"WorkspaceId":"项目","CreatedAt":"2026-12-05T23:54:29.327Z","Cursor":"1","Lifetime":"Persistent","Activity":"Idle"})
    }
    #[test]
    fn SessionsAreATableWithShortIdentifiersInEveryLanguage() {
        for Language in ["en", "zh-Hans", "la"] {
            let Locale = Locale::New(Language);
            let mut Held = SessionValue("7c3576dc-4aec-48f1-8926-69c8a2021c88", "Active");
            Held["Worktree"] = json!({"Id":"w","Name":"fix","Branch":"armillary/fix"});
            let List = json!([
                Held,
                SessionValue("140d76f7-7ba5-4170-91a1-92c8d51c16c2", "Closed")
            ]);
            let Rows = Shown(&Sessions(&Locale, &List, None).unwrap());
            assert_eq!(Rows.len(), 5, "{Rows:?}");
            assert!(Rows[0].starts_with(&Locale.T(M::ColumnSession)));
            assert!(Rows[1].starts_with("7c3576dc  ●") && Rows[1].contains("fix · armillary/fix"));
            assert!(
                Rows[1].split_whitespace().any(|Column| Column == "local")
                    && Rows[1].ends_with("2026-12-05 23:54 UTC")
            );
            assert!(Rows[2].starts_with("140d76f7  ○"), "{Rows:?}");
            assert_eq!(Rows[4], Locale.T(M::ListTotal { Total: "2" }));
            let Empty = Shown(&Sessions(&Locale, &json!([]), None).unwrap());
            assert_eq!(Empty, [Locale.T(M::ListEmpty)]);
        }
    }
    #[test]
    fn ASnapshotShowsTheSessionItsRunsAndPendingApprovals() {
        let Locale = Locale::New("en");
        let Id = "7c3576dc-4aec-48f1-8926-69c8a2021c88";
        let Snapshot = json!({"Session":SessionValue(Id,"Active"),"Cursor":"3","Messages":[{},{}],
            "Runs":[{"Id":"626ba4e6-dab5-4579-8bb4-db1443be7249","SessionId":Id,"State":"AwaitingPermission","CreatedAt":"2026-12-05T23:54:31.103Z"}],
            "Approvals":[{"Id":"approval-1","SessionId":Id,"RunId":"626ba4e6-dab5-4579-8bb4-db1443be7249","Call":{"Id":"c","Name":"Read","Arguments":{}},"Status":"Pending"}]});
        let Rows = Shown(&super::Snapshot(&Locale, &Snapshot, None).unwrap());
        assert!(Rows[0].ends_with(Id), "{Rows:?}");
        assert!(Rows.iter().any(|Row| Row == "Runs"));
        assert!(
            Rows.iter()
                .any(|Row| Row.starts_with("626ba4e6-dab5-4579-8bb4-db1443be7249  ◐"))
        );
        assert!(Rows.iter().any(|Row| Row == "Pending Approvals"));
        assert!(Rows.iter().any(|Row| Row.starts_with("approval-1  Read")));
        // A response that lacks a required field is a protocol fault, not an empty cell.
        assert_eq!(
            super::Snapshot(&Locale, &json!({"Session":{}}), None)
                .unwrap_err()
                .Code,
            "Protocol.Invalid"
        );
    }
    #[test]
    fn ACommandWithoutAViewShowsFieldsAndAConfigurationShowsItsDocument() {
        let Locale = Locale::New("en");
        let Find = crate::App::Commands::Find;
        let Nodes = Response(
            &Locale,
            Find("Workflow", "Nodes").unwrap(),
            &json!({"Items":[{"Id":"n@1"}]}),
            None,
        )
        .unwrap();
        assert_eq!(Shown(&Nodes), ["Items", "  -", "    Id  n@1"]);
        let Document = Response(
            &Locale,
            Find("Config", "Get").unwrap(),
            &json!({"Id":"a","Revision":1}),
            None,
        )
        .unwrap();
        assert_eq!(
            Shown(&Document).join("\n"),
            "{\n  \"Id\": \"a\",\n  \"Revision\": 1\n}"
        );
    }
}
