//! What a command shows, before it is written anywhere: rows of spans, each
//! span a text with a role. `output` renders rows for the terminal and adds
//! style from the role alone, so a row never carries an escape sequence.
use crate::Locale;
use serde_json::Value;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// How many colours the terminal shows. It is one decision for everything
/// the client colours: a 24-bit colour sequence sent to a terminal without
/// 24-bit colour comes out as other colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Depth {
    /// 24-bit colour.
    Full,
    /// The 256-colour palette.
    Indexed,
}
/// The accent colour in 24-bit colour and its entry in the 256-colour palette.
pub const ACCENT: [u8; 3] = [210, 179, 119];
pub const ACCENT_ENTRY: u8 = 179;
impl Depth {
    /// The depth of a terminal, by the variables it sets: 24-bit colour, unless it is
    /// one known to lack it.
    pub fn of(variable: impl Fn(&str) -> Option<String>) -> Self {
        if let Some("truecolor" | "24bit") = variable("COLORTERM").as_deref() {
            return Self::Full;
        }
        if variable("TERM_PROGRAM").as_deref() == Some("Apple_Terminal") {
            return Self::Indexed;
        }
        // Windows sets no TERM, and its consoles draw 24-bit colour.
        let Some(term) = variable("TERM") else {
            return if cfg!(windows) {
                Self::Full
            } else {
                Self::Indexed
            };
        };
        // A multiplexer that does not announce 24-bit colour turns it into the nearest entries.
        let lacking = ["screen", "tmux", "linux", "vt", "ansi", "dumb", "rxvt"];
        if term == "xterm" || lacking.iter().any(|name| term.starts_with(name)) {
            Self::Indexed
        } else {
            Self::Full
        }
    }
    /// The depth of this process's terminal, read once: the one the operator
    /// chose, else the one its variables tell.
    pub fn current() -> Self {
        static CURRENT: std::sync::OnceLock<Depth> = std::sync::OnceLock::new();
        *CURRENT.get_or_init(|| {
            crate::App::State::stateHome()
                .and_then(|home| crate::Terminal::chosenDepth(&home.join("terminal")))
                .ok()
                .flatten()
                .unwrap_or_else(Self::detected)
        })
    }
    /// The depth the variables of this process's terminal tell.
    pub fn detected() -> Self {
        Self::of(|name| std::env::var(name).ok())
    }
}
/// What a span is, which decides how it is styled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Markup {
        modifiers: ratatui::style::Modifier,
        accent: bool,
    },
    Plain,
    Strong,
    Dim,
    Accent,
    Good,
    Warn,
    Bad,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub role: Role,
}
pub type Row = Vec<Span>;

/// A span of one line: control characters are removed and line breaks and
/// tabs become spaces, so that a cell cannot break its row.
pub fn span(text: impl AsRef<str>, role: Role) -> Span {
    Span {
        text: crate::Output::printable(text.as_ref())
            .chars()
            .map(|character| match character {
                '\n' | '\t' => ' ',
                other => other,
            })
            .collect(),
        role,
    }
}
pub fn plain(text: impl AsRef<str>) -> Span {
    span(text, Role::Plain)
}
pub fn dim(text: impl AsRef<str>) -> Span {
    span(text, Role::Dim)
}
/// The display columns a row takes.
pub fn width(row: &[Span]) -> usize {
    row.iter().map(|span| span.text.width()).sum()
}

/// The pieces a row may break between: a run of narrow characters, one
/// space, or one wide character (text without spaces breaks anywhere).
fn tokens(text: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut word = None;
    for (index, grapheme) in text.grapheme_indices(true) {
        let alone = grapheme.width() != 1 || grapheme.chars().all(char::is_whitespace);
        if alone {
            if let Some(start) = word.take() {
                tokens.push(&text[start..index]);
            }
            tokens.push(grapheme);
        } else if word.is_none() {
            word = Some(index);
        }
    }
    if let Some(start) = word {
        tokens.push(&text[start..]);
    }
    tokens
}
/// The row as rows no wider than `limit` display columns, broken at spaces
/// and between wide characters, and inside a word only when the word is
/// wider than a row; each piece keeps the role of its span. A row without
/// text is one empty row.
pub fn wrap(row: &[Span], limit: usize) -> Vec<Row> {
    fn push(rows: &mut [Row], text: &str, role: Role) {
        let row = rows.last_mut().expect("A row");
        match row.last_mut() {
            Some(last) if last.role == role => last.text.push_str(text),
            _ => row.push(Span {
                text: text.to_owned(),
                role,
            }),
        }
    }
    let limit = limit.max(1);
    let mut rows = vec![Row::new()];
    let mut taken = 0;
    for part in row {
        for token in tokens(&part.text) {
            let cells = token.width();
            if taken > 0 && taken + cells > limit {
                rows.push(Row::new());
                taken = 0;
                // The space a row breaks at is the break.
                if token.chars().all(char::is_whitespace) {
                    continue;
                }
            }
            if cells <= limit {
                push(&mut rows, token, part.role);
                taken += cells;
                continue;
            }
            for grapheme in token.graphemes(true) {
                let cells = grapheme.width();
                if taken > 0 && taken + cells > limit {
                    rows.push(Row::new());
                    taken = 0;
                }
                push(&mut rows, grapheme, part.role);
                taken += cells;
            }
        }
    }
    rows
}

/// The rows a command shows, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text {
    pub rows: Vec<Row>,
    tableRows: std::collections::BTreeSet<usize>,
    hanging: std::collections::BTreeMap<usize, (usize, Row)>,
}
impl Text {
    pub fn row(&mut self, row: Row) -> &mut Self {
        self.rows.push(row);
        self
    }
    /// A prefix on the first display line and a continuation for wrapped lines.
    pub(crate) fn prefixed(&mut self, mut first: Row, rest: Row, body: Row) {
        if !first.is_empty() {
            self.hanging.insert(self.rows.len(), (first.len(), rest));
        }
        first.extend(body);
        self.row(first);
    }
    pub fn line(&mut self, text: impl AsRef<str>) -> &mut Self {
        self.row(vec![plain(text)])
    }
    pub fn blank(&mut self) -> &mut Self {
        self.row(Vec::new())
    }
    /// A section title, after a blank row unless it opens the text.
    pub fn heading(&mut self, title: impl AsRef<str>) -> &mut Self {
        if !self.rows.is_empty() {
            self.blank();
        }
        self.row(vec![span(title, Role::Strong)])
    }
    /// A closing remark such as a count, after a blank row.
    pub fn summary(&mut self, text: impl AsRef<str>) -> &mut Self {
        if !self.rows.is_empty() {
            self.blank();
        }
        self.row(vec![dim(text)])
    }
    pub fn rows(&mut self, rows: impl IntoIterator<Item = Row>) -> &mut Self {
        self.rows.extend(rows);
        self
    }
    /// Appends a pre-aligned table. These rows are cut rather than wrapped.
    pub fn table(&mut self, table: &Table, limit: Option<usize>) -> &mut Self {
        let rows = table.boundedRows(limit);
        self.tableRows
            .extend(self.rows.len()..self.rows.len() + rows.len());
        self.rows(rows)
    }
    pub fn append(&mut self, other: Self) -> &mut Self {
        let start = self.rows.len();
        self.tableRows
            .extend(other.tableRows.into_iter().map(|index| index + start));
        self.hanging.extend(
            other
                .hanging
                .into_iter()
                .map(|(index, prefix)| (index + start, prefix)),
        );
        self.rows(other.rows)
    }
    pub fn tableWidth(&self) -> usize {
        self.tableRows
            .iter()
            .map(|index| width(&self.rows[*index]))
            .fold(0, usize::max)
    }
    pub fn reflow(&self, limit: usize) -> Vec<Row> {
        (0..self.rows.len())
            .flat_map(|index| self.reflowRow(index, limit))
            .collect()
    }
    pub(crate) fn reflowRow(&self, index: usize, limit: usize) -> Vec<Row> {
        let row = &self.rows[index];
        if let Some((count, continuation)) = self.hanging.get(&index) {
            let (first, content) = row.split_at(*count);
            let gutter = width(first).max(width(continuation));
            if limit >= gutter + 2 {
                return wrap(content, limit - gutter)
                    .into_iter()
                    .enumerate()
                    .map(|(index, body)| {
                        let mut line = if index == 0 {
                            first.to_vec()
                        } else {
                            continuation.clone()
                        };
                        line.extend(body);
                        line
                    })
                    .collect();
            }
        }
        if self.tableRows.contains(&index) {
            vec![cut(row, limit)]
        } else {
            wrap(row, limit)
        }
    }
    pub fn unstyled(&self) -> String {
        self.rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|part| part.text.as_str())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
    /// The widest row, in display columns.
    pub fn width(&self) -> usize {
        self.rows.iter().map(|row| width(row)).fold(0, usize::max)
    }
    /// Text that has no layout of its own: one plain row per line.
    pub fn lines(text: &str) -> Self {
        Self {
            rows: text.lines().map(|line| vec![plain(line)]).collect(),
            ..Self::default()
        }
    }
}

const GUTTER: usize = 2;
const CUT: &str = "…";
/// Narrowest a flexible column is cut to.
const FLEXIBLE_LEAST: usize = 12;

/// Columns under a header, aligned by display width.
pub struct Table {
    header: Vec<String>,
    cells: Vec<Vec<Row>>,
    flexible: Option<usize>,
}
impl Table {
    pub fn new(header: impl IntoIterator<Item = String>) -> Self {
        Self {
            header: header.into_iter().collect(),
            cells: Vec::new(),
            flexible: None,
        }
    }
    /// Names the column that is cut when the table is wider than the terminal.
    pub fn flexible(mut self, column: usize) -> Self {
        self.flexible = Some(column);
        self
    }
    pub fn push(&mut self, cells: Vec<Row>) {
        self.cells.push(cells);
    }
    pub fn len(&self) -> usize {
        self.cells.len()
    }
    /// The same table adapted to a bounded width, sharing unused column room.
    fn boundedRows(&self, limit: Option<usize>) -> Vec<Row> {
        let Some(limit) = limit.map(|limit| limit.max(1)) else {
            return self.rows(None);
        };
        let mut widths = self.widths();
        let mut room = limit.saturating_sub(GUTTER * widths.len().saturating_sub(1));
        let mut order: Vec<_> = (0..widths.len()).collect();
        order.sort_by_key(|&index| widths[index]);
        let columns = order.len();
        for (placed, index) in order.into_iter().enumerate() {
            widths[index] = widths[index].min((room / (columns - placed)).max(1));
            room = room.saturating_sub(widths[index]);
        }
        self.laidOut(&widths)
            .into_iter()
            .map(|row| cut(&row, limit))
            .collect()
    }
    fn widths(&self) -> Vec<usize> {
        let mut widths: Vec<_> = self.header.iter().map(|label| label.width()).collect();
        for cells in &self.cells {
            for (index, cell) in cells.iter().enumerate().take(widths.len()) {
                widths[index] = widths[index].max(width(cell));
            }
        }
        widths
    }
    fn laidOut(&self, widths: &[usize]) -> Vec<Row> {
        let header: Vec<Row> = self.header.iter().map(|label| vec![dim(label)]).collect();
        std::iter::once(&header)
            .chain(self.cells.iter())
            .map(|cells| layout(cells, widths))
            .collect()
    }
    /// The header row and one row per entry. `limit` is the display width
    /// available, when it is known.
    pub fn rows(&self, limit: Option<usize>) -> Vec<Row> {
        let columns = self.header.len();
        let mut widths = self.widths();
        if let (Some(limit), Some(flexible)) = (limit, self.flexible)
            && flexible < columns
        {
            let others: usize = widths.iter().sum::<usize>() - widths[flexible]
                + GUTTER * columns.saturating_sub(1);
            let room = limit.saturating_sub(others).max(FLEXIBLE_LEAST);
            widths[flexible] = widths[flexible].min(room);
        }
        self.laidOut(&widths)
    }
}
/// One table row: each cell cut to its column and padded, except the last.
fn layout(cells: &[Row], widths: &[usize]) -> Row {
    let mut row = Row::new();
    let last = cells.len().min(widths.len()).saturating_sub(1);
    for (column, cell) in cells.iter().enumerate().take(widths.len()) {
        let cell = fit(cell, widths[column]);
        let taken = width(&cell);
        row.extend(cell);
        if column < last {
            row.push(plain(" ".repeat(widths[column] - taken + GUTTER)));
        }
    }
    row
}
/// A row no wider than `limit`, ending in an ellipsis when it was cut.
pub fn cut(row: &[Span], limit: usize) -> Row {
    fit(row, limit)
}
/// A cell no wider than `limit`, ending in an ellipsis when it was cut.
fn fit(cell: &[Span], limit: usize) -> Row {
    if width(cell) <= limit {
        return cell.to_vec();
    }
    let room = limit.saturating_sub(CUT.width());
    let mut taken = 0;
    let mut row = Row::new();
    for part in cell {
        let mut kept = String::new();
        for grapheme in part.text.graphemes(true) {
            if taken + grapheme.width() > room {
                break;
            }
            taken += grapheme.width();
            kept.push_str(grapheme);
        }
        let whole = kept.len() == part.text.len();
        row.push(Span {
            text: kept,
            role: part.role,
        });
        if !whole {
            break;
        }
    }
    row.push(dim(CUT));
    row
}

/// Labels beside their values, the labels padded to the widest.
#[derive(Default)]
pub struct Detail {
    entries: Vec<(String, Row)>,
}
impl Detail {
    pub fn push(&mut self, label: impl Into<String>, value: Row) -> &mut Self {
        self.entries.push((label.into(), value));
        self
    }
    pub fn text(&mut self, label: impl Into<String>, value: impl AsRef<str>) -> &mut Self {
        self.push(label, vec![plain(value)])
    }
    pub fn rows(&self) -> Vec<Row> {
        let widest = self
            .entries
            .iter()
            .map(|(label, _)| label.width())
            .fold(0, usize::max);
        self.entries
            .iter()
            .map(|(label, value)| {
                let mut row = vec![
                    dim(label),
                    plain(" ".repeat(widest - label.width() + GUTTER)),
                ];
                row.extend(value.iter().cloned());
                row
            })
            .collect()
    }
}

/// The mark and role of a wire state. One table, so that a state looks the
/// same in every view; a state it lacks is shown without a mark.
pub fn stateMark(state: &str) -> Option<(&'static str, Role)> {
    Some(match state {
        "active" | "running" | "streaming" | "ready" | "enabled" | "healthy" | "closing"
        | "pausing" | "dispatched" => ("●", Role::Good),
        "awaitingPermission" | "waitingApproval" | "waiting" | "pending" | "blocked"
        | "halfOpen" => ("◐", Role::Accent),
        "queued" | "scheduled" | "submitted" | "prepared" => ("◌", Role::Dim),
        "paused" => ("‖", Role::Dim),
        "completed" | "approved" | "consumed" | "captured" | "exited" | "settled" => {
            ("✓", Role::Good)
        }
        "failed" | "interrupted" | "timedOut" | "denied" | "exhausted" | "expired" | "missed"
        | "unavailable" | "revoked" | "open" => ("✗", Role::Bad),
        "closed" | "cancelled" | "stopped" | "disabled" | "deleted" | "withdrawn" | "skipped"
        | "omitted" => ("○", Role::Dim),
        "unknown" | "reconcileRequired" | "uncertain" => ("?", Role::Warn),
        _ => return None,
    })
}
/// A state as a cell: its mark, then its name in the selected language.
pub fn state(locale: &Locale, state: &str) -> Row {
    let name = locale.state(state);
    match stateMark(state) {
        Some((mark, role)) => vec![span(mark, role), plain(format!(" {name}"))],
        None => vec![plain(name)],
    }
}

/// Characters of an identifier a list shows.
const SHORT_ID: usize = 8;
/// The start of an identifier, as lists show Sessions and Runs.
pub fn shortId(id: &str) -> &str {
    match id.char_indices().nth(SHORT_ID) {
        Some((end, _)) => &id[..end],
        None => id,
    }
}

const INDENT: usize = 2;
/// The fields of an object that has no view of its own: one row per field,
/// nested objects indented under their name, lists of scalars on one row.
pub fn record(value: &Value) -> Text {
    let mut text = Text::default();
    fields(&mut text, value, 0);
    text
}
fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::Null => Some("—".into()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Number(number) => Some(number.to_string()),
        Value::String(text) => Some(text.clone()),
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Array(_) | Value::Object(_) => None,
                other => scalar(other),
            })
            .collect::<Option<Vec<_>>>()
            .map(|items| items.join(", ")),
        Value::Object(_) => None,
    }
}
fn fields(text: &mut Text, value: &Value, depth: usize) {
    let pad = " ".repeat(depth * INDENT);
    match value {
        Value::Object(object) => {
            let widest = object
                .iter()
                .filter(|(_, field)| scalar(field).is_some())
                .map(|(name, _)| name.width())
                .fold(0, usize::max);
            for (name, field) in object {
                match scalar(field) {
                    Some(shown) => {
                        let gap = " ".repeat(widest - name.width() + GUTTER);
                        text.row(vec![dim(format!("{pad}{name}")), plain(gap), plain(shown)]);
                    }
                    None => {
                        text.row(vec![dim(format!("{pad}{name}"))]);
                        fields(text, field, depth + 1);
                    }
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                match scalar(item) {
                    Some(shown) => {
                        text.row(vec![dim(format!("{pad}- ")), plain(shown)]);
                    }
                    None => {
                        text.row(vec![dim(format!("{pad}-"))]);
                        fields(text, item, depth + 1);
                    }
                }
            }
        }
        other => {
            // A scalar at the top is the whole record.
            if let Some(shown) = scalar(other) {
                text.row(vec![plain(format!("{pad}{shown}"))]);
            }
        }
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn wrappingBreaksAtSpacesAndWideCharactersAndKeepsRoles() {
        let shown = |row: &[Span], limit| -> Vec<Vec<(String, Role)>> {
            wrap(row, limit)
                .into_iter()
                .map(|row| row.into_iter().map(|span| (span.text, span.role)).collect())
                .collect()
        };
        let row = vec![span("ab中文", Role::Accent), dim("cd e\u{301}f")];
        assert_eq!(
            shown(&row, 4),
            [
                vec![("ab中".to_owned(), Role::Accent)],
                vec![
                    ("文".to_owned(), Role::Accent),
                    ("cd".to_owned(), Role::Dim)
                ],
                vec![("e\u{301}f".to_owned(), Role::Dim)],
            ]
        );
        // A word moves to the next row whole; one wider than a row is cut.
        let words = shown(&[plain("list the capability abcdefghijkl")], 10);
        let words: Vec<&str> = words.iter().map(|row| row[0].0.as_str()).collect();
        assert_eq!(words, ["list the ", "capability", "abcdefghij", "kl"]);
        // A wide character alone on a narrower row still takes a row.
        assert_eq!(wrap(&[plain("中中")], 1).len(), 2);
        assert_eq!(wrap(&[], 10), [Row::new()]);
    }
    use serde_json::json;
    fn shown(row: &[Span]) -> String {
        row.iter().map(|span| span.text.as_str()).collect()
    }
    #[test]
    fn columnsStartAtTheSameDisplayColumnWithWideText() {
        let mut table = Table::new(["会话".to_string(), "State".into(), "工作区".into()]);
        table.push(vec![
            vec![plain("7c3576dc")],
            vec![plain("活动中")],
            vec![plain("项目")],
        ]);
        table.push(vec![
            vec![plain("14")],
            vec![plain("closed")],
            vec![plain("w")],
        ]);
        let rows: Vec<String> = table.rows(None).iter().map(|row| shown(row)).collect();
        let column = |row: &str, text: &str| row[..row.find(text).unwrap()].width();
        assert_eq!(column(&rows[0], "State"), 10);
        assert_eq!(column(&rows[1], "活动中"), 10);
        assert_eq!(column(&rows[2], "closed"), 10);
        assert_eq!(column(&rows[0], "工作区"), 18);
        assert_eq!(column(&rows[1], "项目"), 18);
        assert_eq!(column(&rows[2], "w"), 18);
        // The last column is not padded.
        assert!(rows.iter().all(|row| !row.ends_with(' ')));
    }
    #[test]
    fn theFlexibleColumnIsCutToTheTerminalAndOthersAreKept() {
        let mut table = Table::new(["ID".to_string(), "Text".into(), "State".into()]).flexible(1);
        table.push(vec![
            vec![plain("a")],
            vec![plain("中文中文中文中文中文中文中文中文")],
            vec![plain("done")],
        ]);
        let rows = table.rows(Some(30));
        let line = shown(&rows[1]);
        assert!(line.width() <= 30, "{line}");
        assert!(line.contains(CUT) && line.ends_with("done"), "{line}");
        // A terminal narrower than the other columns still shows them whole.
        let narrow = shown(&table.rows(Some(4))[1]);
        assert!(
            narrow.ends_with("done") && narrow.starts_with('a'),
            "{narrow}"
        );
    }
    #[test]
    fn spansLoseControlCharactersAndLineBreaks() {
        assert_eq!(span("a\u{1b}[31mb\nc\td", Role::Bad).text, "a[31mb c d");
    }
    #[test]
    fn detailLabelsArePaddedToTheWidest() {
        let mut detail = Detail::default();
        detail.text("状态", "a").text("Workspace", "b");
        let rows: Vec<String> = detail.rows().iter().map(|row| shown(row)).collect();
        assert_eq!(rows, ["状态       a", "Workspace  b"]);
    }
    #[test]
    fn everyStateWithANameHasAMarkAndOneStateHasOneMark() {
        let locale = Locale::new("en");
        for name in [
            "active",
            "completed",
            "failed",
            "closed",
            "awaitingPermission",
            "queued",
            "paused",
            "reconcileRequired",
        ] {
            assert!(stateMark(name).is_some(), "{name}");
        }
        assert_eq!(stateMark("completed"), Some(("✓", Role::Good)));
        assert_eq!(shown(&state(&locale, "completed")), "✓ Completed");
        assert_eq!(shown(&state(&locale, "novel")), "novel");
    }
    #[test]
    fn identifiersAreShortenedOnACharacterBoundary() {
        assert_eq!(shortId("7c3576dc-4aec-48f1"), "7c3576dc");
        assert_eq!(shortId("short"), "short");
        assert_eq!(shortId("中文中文中文中文中文"), "中文中文中文中文");
    }
    #[test]
    fn recordsShowFieldsNestedObjectsAndScalarLists() {
        let text = record(
            &json!({"id":"a","limits":{"turns":4},"tools":["Read","Grep"],"runs":[{"id":"r"}],"none":null}),
        );
        let rows: Vec<String> = text.rows.iter().map(|row| shown(row)).collect();
        assert_eq!(
            rows,
            [
                "id     a",
                "limits",
                "  turns  4",
                "tools  Read, Grep",
                "runs",
                "  -",
                "    id  r",
                "none   —",
            ]
        );
    }
}
