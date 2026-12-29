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
pub enum Depth {
    /// 24-bit colour.
    Full,
    /// The 256-colour palette.
    Indexed,
}
/// The accent colour in 24-bit colour and its entry in the 256-colour palette.
pub const AccentColour: [u8; 3] = [210, 179, 119];
pub const AccentEntry: u8 = 179;
/// A `#rrggbb` colour.
pub fn HexColour(Text: &str) -> Option<[u8; 3]> {
    let Digits = Text.strip_prefix('#').filter(|Digits| Digits.len() == 6)?;
    let Channel = |At: usize| u8::from_str_radix(Digits.get(At..At + 2)?, 16).ok();
    Some([Channel(0)?, Channel(2)?, Channel(4)?])
}
/// The nearest entry of the 256-colour palette's colour cube.
pub fn CubeEntry([R, G, B]: [u8; 3]) -> u8 {
    let Step = |Channel: u8| match Channel {
        0..48 => 0,
        48..115 => 1,
        Channel => (Channel - 35) / 40,
    };
    16 + 36 * Step(R) + 6 * Step(G) + Step(B)
}
impl Depth {
    /// The depth of a terminal, by the variables it sets: 24-bit colour, unless it is
    /// one known to lack it.
    pub fn Of(Variable: impl Fn(&str) -> Option<String>) -> Self {
        if let Some("truecolor" | "24bit") = Variable("COLORTERM").as_deref() {
            return Self::Full;
        }
        if Variable("TERM_PROGRAM").as_deref() == Some("Apple_Terminal") {
            return Self::Indexed;
        }
        // Windows sets no TERM, and its consoles draw 24-bit colour.
        let Some(Term) = Variable("TERM") else {
            return if cfg!(windows) {
                Self::Full
            } else {
                Self::Indexed
            };
        };
        // A multiplexer that does not announce 24-bit colour turns it into the nearest entries.
        let Lacking = ["screen", "tmux", "linux", "vt", "ansi", "dumb", "rxvt"];
        if Term == "xterm" || Lacking.iter().any(|Name| Term.starts_with(Name)) {
            Self::Indexed
        } else {
            Self::Full
        }
    }
    /// The depth of this process's terminal, read once: the one the operator
    /// chose, else the one its variables tell.
    pub fn Current() -> Self {
        static Current: std::sync::OnceLock<Depth> = std::sync::OnceLock::new();
        *Current.get_or_init(|| {
            crate::App::State::StateHome()
                .and_then(|Home| crate::Terminal::ChosenDepth(&Home.join("terminal")))
                .ok()
                .flatten()
                .unwrap_or_else(Self::Detected)
        })
    }
    /// The depth the variables of this process's terminal tell.
    pub fn Detected() -> Self {
        Self::Of(|Name| std::env::var(Name).ok())
    }
}
/// What a span is, which decides how it is styled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Markup {
        Modifiers: ratatui::style::Modifier,
        Accent: bool,
    },
    Plain,
    Strong,
    Dim,
    Accent,
    Good,
    Warn,
    Bad,
    /// Work under way.
    Run,
    /// A colour that names its object, such as a Recipe's.
    Colour([u8; 3]),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub Text: String,
    pub Role: Role,
}
pub type Row = Vec<Span>;

/// A span of one line: control characters are removed and line breaks and
/// tabs become spaces, so that a cell cannot break its row.
pub fn Span(Text: impl AsRef<str>, Role: Role) -> Span {
    Span {
        Text: crate::Output::Printable(Text.as_ref())
            .chars()
            .map(|Character| match Character {
                '\n' | '\t' => ' ',
                Other => Other,
            })
            .collect(),
        Role,
    }
}
pub fn Plain(Text: impl AsRef<str>) -> Span {
    Span(Text, Role::Plain)
}
pub fn Dim(Text: impl AsRef<str>) -> Span {
    Span(Text, Role::Dim)
}
/// The display columns a row takes.
pub fn Width(Row: &[Span]) -> usize {
    Row.iter().map(|Span| Span.Text.width()).sum()
}

/// The pieces a row may break between: a run of narrow characters, one
/// space, or one wide character (text without spaces breaks anywhere).
fn Tokens(Text: &str) -> Vec<&str> {
    let mut Tokens = Vec::new();
    let mut Word = None;
    for (Index, Grapheme) in Text.grapheme_indices(true) {
        let Alone = Grapheme.width() != 1 || Grapheme.chars().all(char::is_whitespace);
        if Alone {
            if let Some(Start) = Word.take() {
                Tokens.push(&Text[Start..Index]);
            }
            Tokens.push(Grapheme);
        } else if Word.is_none() {
            Word = Some(Index);
        }
    }
    if let Some(Start) = Word {
        Tokens.push(&Text[Start..]);
    }
    Tokens
}
/// The row as rows no wider than `limit` display columns, broken at spaces
/// and between wide characters, and inside a word only when the word is
/// wider than a row; each piece keeps the role of its span. A row without
/// text is one empty row.
pub fn Wrap(Row: &[Span], Limit: usize) -> Vec<Row> {
    fn Push(Rows: &mut [Row], Text: &str, Role: Role) {
        let Row = Rows.last_mut().expect("A row");
        match Row.last_mut() {
            Some(Last) if Last.Role == Role => Last.Text.push_str(Text),
            _ => Row.push(Span {
                Text: Text.to_owned(),
                Role,
            }),
        }
    }
    let Limit = Limit.max(1);
    let mut Rows = vec![Row::new()];
    let mut Taken = 0;
    for Part in Row {
        for Token in Tokens(&Part.Text) {
            let Cells = Token.width();
            if Taken > 0 && Taken + Cells > Limit {
                Rows.push(Row::new());
                Taken = 0;
                // The space a row breaks at is the break.
                if Token.chars().all(char::is_whitespace) {
                    continue;
                }
            }
            if Cells <= Limit {
                Push(&mut Rows, Token, Part.Role);
                Taken += Cells;
                continue;
            }
            for Grapheme in Token.graphemes(true) {
                let Cells = Grapheme.width();
                if Taken > 0 && Taken + Cells > Limit {
                    Rows.push(Row::new());
                    Taken = 0;
                }
                Push(&mut Rows, Grapheme, Part.Role);
                Taken += Cells;
            }
        }
    }
    Rows
}

/// The rows a command shows, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text {
    pub Rows: Vec<Row>,
    TableRows: std::collections::BTreeSet<usize>,
    Hanging: std::collections::BTreeMap<usize, (usize, Row)>,
}
impl Text {
    pub fn Row(&mut self, Row: Row) -> &mut Self {
        self.Rows.push(Row);
        self
    }
    /// A prefix on the first display line and a continuation for wrapped lines.
    pub(crate) fn Prefixed(&mut self, mut First: Row, Rest: Row, Body: Row) {
        if !First.is_empty() {
            self.Hanging.insert(self.Rows.len(), (First.len(), Rest));
        }
        First.extend(Body);
        self.Row(First);
    }
    pub fn Line(&mut self, Text: impl AsRef<str>) -> &mut Self {
        self.Row(vec![Plain(Text)])
    }
    pub fn Blank(&mut self) -> &mut Self {
        self.Row(Vec::new())
    }
    /// A section title, after a blank row unless it opens the text.
    pub fn Heading(&mut self, Title: impl AsRef<str>) -> &mut Self {
        if !self.Rows.is_empty() {
            self.Blank();
        }
        self.Row(vec![Span(Title, Role::Strong)])
    }
    /// A closing remark such as a count, after a blank row.
    pub fn Summary(&mut self, Text: impl AsRef<str>) -> &mut Self {
        if !self.Rows.is_empty() {
            self.Blank();
        }
        self.Row(vec![Dim(Text)])
    }
    pub fn Rows(&mut self, Rows: impl IntoIterator<Item = Row>) -> &mut Self {
        self.Rows.extend(Rows);
        self
    }
    /// Appends a pre-aligned table. These rows are cut rather than wrapped.
    pub fn Table(&mut self, Table: &Table, Limit: Option<usize>) -> &mut Self {
        let Rows = Table.BoundedRows(Limit);
        self.TableRows
            .extend(self.Rows.len()..self.Rows.len() + Rows.len());
        self.Rows(Rows)
    }
    pub fn Append(&mut self, Other: Self) -> &mut Self {
        let Start = self.Rows.len();
        self.TableRows
            .extend(Other.TableRows.into_iter().map(|Index| Index + Start));
        self.Hanging.extend(
            Other
                .Hanging
                .into_iter()
                .map(|(Index, Prefix)| (Index + Start, Prefix)),
        );
        self.Rows(Other.Rows)
    }
    pub fn TableWidth(&self) -> usize {
        self.TableRows
            .iter()
            .map(|Index| Width(&self.Rows[*Index]))
            .fold(0, usize::max)
    }
    pub fn Reflow(&self, Limit: usize) -> Vec<Row> {
        (0..self.Rows.len())
            .flat_map(|Index| self.ReflowRow(Index, Limit))
            .collect()
    }
    pub(crate) fn ReflowRow(&self, Index: usize, Limit: usize) -> Vec<Row> {
        let Row = &self.Rows[Index];
        if let Some((Count, Continuation)) = self.Hanging.get(&Index) {
            let (First, Content) = Row.split_at(*Count);
            let Gutter = Width(First).max(Width(Continuation));
            if Limit >= Gutter + 2 {
                return Wrap(Content, Limit - Gutter)
                    .into_iter()
                    .enumerate()
                    .map(|(Index, Body)| {
                        let mut Line = if Index == 0 {
                            First.to_vec()
                        } else {
                            Continuation.clone()
                        };
                        Line.extend(Body);
                        Line
                    })
                    .collect();
            }
        }
        if self.TableRows.contains(&Index) {
            vec![Cut(Row, Limit)]
        } else {
            Wrap(Row, Limit)
        }
    }
    pub fn Unstyled(&self) -> String {
        self.Rows
            .iter()
            .map(|Row| {
                Row.iter()
                    .map(|Part| Part.Text.as_str())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
    /// The widest row, in display columns.
    pub fn Width(&self) -> usize {
        self.Rows.iter().map(|Row| Width(Row)).fold(0, usize::max)
    }
    /// Text that has no layout of its own: one plain row per line.
    pub fn Lines(Text: &str) -> Self {
        Self {
            Rows: Text.lines().map(|Line| vec![Plain(Line)]).collect(),
            ..Self::default()
        }
    }
}

const GutterWidth: usize = 2;
const CutMark: &str = "…";
/// Narrowest a flexible column is cut to.
const FlexibleLeast: usize = 12;

/// Columns under a header, aligned by display width.
pub struct Table {
    Header: Vec<String>,
    Cells: Vec<Vec<Row>>,
    Flexible: Option<usize>,
}
impl Table {
    pub fn New(Header: impl IntoIterator<Item = String>) -> Self {
        Self {
            Header: Header.into_iter().collect(),
            Cells: Vec::new(),
            Flexible: None,
        }
    }
    /// Names the column that is cut when the table is wider than the terminal.
    pub fn Flexible(mut self, Column: usize) -> Self {
        self.Flexible = Some(Column);
        self
    }
    pub fn Push(&mut self, Cells: Vec<Row>) {
        self.Cells.push(Cells);
    }
    pub fn Len(&self) -> usize {
        self.Cells.len()
    }
    /// The same table adapted to a bounded width, sharing unused column room.
    fn BoundedRows(&self, Limit: Option<usize>) -> Vec<Row> {
        let Some(Limit) = Limit.map(|Limit| Limit.max(1)) else {
            return self.Rows(None);
        };
        let mut Widths = self.Widths();
        let mut Room = Limit.saturating_sub(GutterWidth * Widths.len().saturating_sub(1));
        let mut Order: Vec<_> = (0..Widths.len()).collect();
        Order.sort_by_key(|&Index| Widths[Index]);
        let Columns = Order.len();
        for (Placed, Index) in Order.into_iter().enumerate() {
            Widths[Index] = Widths[Index].min((Room / (Columns - Placed)).max(1));
            Room = Room.saturating_sub(Widths[Index]);
        }
        self.LaidOut(&Widths)
            .into_iter()
            .map(|Row| Cut(&Row, Limit))
            .collect()
    }
    fn Widths(&self) -> Vec<usize> {
        let mut Widths: Vec<_> = self.Header.iter().map(|Label| Label.width()).collect();
        for Cells in &self.Cells {
            for (Index, Cell) in Cells.iter().enumerate().take(Widths.len()) {
                Widths[Index] = Widths[Index].max(Width(Cell));
            }
        }
        Widths
    }
    fn LaidOut(&self, Widths: &[usize]) -> Vec<Row> {
        let Header: Vec<Row> = self.Header.iter().map(|Label| vec![Dim(Label)]).collect();
        std::iter::once(&Header)
            .chain(self.Cells.iter())
            .map(|Cells| Layout(Cells, Widths))
            .collect()
    }
    /// The header row and one row per entry. `limit` is the display width
    /// available, when it is known.
    pub fn Rows(&self, Limit: Option<usize>) -> Vec<Row> {
        let Columns = self.Header.len();
        let mut Widths = self.Widths();
        if let (Some(Limit), Some(Flexible)) = (Limit, self.Flexible)
            && Flexible < Columns
        {
            let Others: usize = Widths.iter().sum::<usize>() - Widths[Flexible]
                + GutterWidth * Columns.saturating_sub(1);
            let Room = Limit.saturating_sub(Others).max(FlexibleLeast);
            Widths[Flexible] = Widths[Flexible].min(Room);
        }
        self.LaidOut(&Widths)
    }
}
/// One table row: each cell cut to its column and padded, except the last.
fn Layout(Cells: &[Row], Widths: &[usize]) -> Row {
    let mut Row = Row::new();
    let Last = Cells.len().min(Widths.len()).saturating_sub(1);
    for (Column, Cell) in Cells.iter().enumerate().take(Widths.len()) {
        let Cell = Fit(Cell, Widths[Column]);
        let Taken = Width(&Cell);
        Row.extend(Cell);
        if Column < Last {
            Row.push(Plain(" ".repeat(Widths[Column] - Taken + GutterWidth)));
        }
    }
    Row
}
/// A row no wider than `limit`, ending in an ellipsis when it was cut.
pub fn Cut(Row: &[Span], Limit: usize) -> Row {
    Fit(Row, Limit)
}
/// A cell no wider than `limit`, ending in an ellipsis when it was cut.
fn Fit(Cell: &[Span], Limit: usize) -> Row {
    if Width(Cell) <= Limit {
        return Cell.to_vec();
    }
    let Room = Limit.saturating_sub(CutMark.width());
    let mut Taken = 0;
    let mut Row = Row::new();
    for Part in Cell {
        let mut Kept = String::new();
        for Grapheme in Part.Text.graphemes(true) {
            if Taken + Grapheme.width() > Room {
                break;
            }
            Taken += Grapheme.width();
            Kept.push_str(Grapheme);
        }
        let Whole = Kept.len() == Part.Text.len();
        Row.push(Span {
            Text: Kept,
            Role: Part.Role,
        });
        if !Whole {
            break;
        }
    }
    Row.push(Dim(CutMark));
    Row
}

/// Labels beside their values, the labels padded to the widest.
#[derive(Default)]
pub struct Detail {
    Entries: Vec<(String, Row)>,
}
impl Detail {
    pub fn Push(&mut self, Label: impl Into<String>, Value: Row) -> &mut Self {
        self.Entries.push((Label.into(), Value));
        self
    }
    pub fn Text(&mut self, Label: impl Into<String>, Value: impl AsRef<str>) -> &mut Self {
        self.Push(Label, vec![Plain(Value)])
    }
    pub fn Rows(&self) -> Vec<Row> {
        let Widest = self
            .Entries
            .iter()
            .map(|(Label, _)| Label.width())
            .fold(0, usize::max);
        self.Entries
            .iter()
            .map(|(Label, Value)| {
                let mut Row = vec![
                    Dim(Label),
                    Plain(" ".repeat(Widest - Label.width() + GutterWidth)),
                ];
                Row.extend(Value.iter().cloned());
                Row
            })
            .collect()
    }
}

/// The mark and role of a wire state. One table, so that a state looks the
/// same in every view; a state it lacks is shown without a mark.
pub fn StateMark(State: &str) -> Option<(&'static str, Role)> {
    Some(match State {
        "Active" | "Running" | "Streaming" | "Ready" | "Enabled" | "Healthy" | "Closing"
        | "Pausing" | "Dispatched" => ("●", Role::Good),
        "AwaitingPermission" | "WaitingApproval" | "Waiting" | "Pending" | "Blocked"
        | "HalfOpen" => ("◐", Role::Accent),
        "Queued" | "Scheduled" | "Submitted" | "Prepared" => ("◌", Role::Dim),
        "Paused" => ("‖", Role::Dim),
        "Completed" | "Approved" | "Consumed" | "Captured" | "Exited" | "Settled" => {
            ("✓", Role::Good)
        }
        "Failed" | "Interrupted" | "TimedOut" | "Denied" | "Exhausted" | "Expired" | "Missed"
        | "Unavailable" | "Revoked" | "Open" => ("✗", Role::Bad),
        "Closed" | "Cancelled" | "Stopped" | "Disabled" | "Deleted" | "Withdrawn" | "Skipped"
        | "Omitted" => ("○", Role::Dim),
        "Unknown" | "ReconcileRequired" | "Uncertain" => ("?", Role::Warn),
        _ => return None,
    })
}
/// A state as a cell: its mark, then its name in the selected language.
pub fn State(Locale: &Locale, State: &str) -> Row {
    let Name = Locale.State(State);
    match StateMark(State) {
        Some((Mark, Role)) => vec![Span(Mark, Role), Plain(format!(" {Name}"))],
        None => vec![Plain(Name)],
    }
}

/// Characters of an identifier a list shows.
const ShortIdLength: usize = 8;
/// The start of an identifier, as lists show Sessions and Runs.
pub fn ShortId(Id: &str) -> &str {
    match Id.char_indices().nth(ShortIdLength) {
        Some((End, _)) => &Id[..End],
        None => Id,
    }
}

const IndentWidth: usize = 2;
/// The fields of an object that has no view of its own: one row per field,
/// nested objects indented under their name, lists of scalars on one row.
pub fn Record(Value: &Value) -> Text {
    let mut Text = Text::default();
    Fields(&mut Text, Value, 0);
    Text
}
fn Scalar(Value: &Value) -> Option<String> {
    match Value {
        Value::Null => Some("—".into()),
        Value::Bool(Flag) => Some(Flag.to_string()),
        Value::Number(Number) => Some(Number.to_string()),
        Value::String(Text) => Some(Text.clone()),
        Value::Array(Items) => Items
            .iter()
            .map(|Item| match Item {
                Value::Array(_) | Value::Object(_) => None,
                Other => Scalar(Other),
            })
            .collect::<Option<Vec<_>>>()
            .map(|Items| Items.join(", ")),
        Value::Object(_) => None,
    }
}
fn Fields(Text: &mut Text, Value: &Value, Depth: usize) {
    let Pad = " ".repeat(Depth * IndentWidth);
    match Value {
        Value::Object(Object) => {
            let Widest = Object
                .iter()
                .filter(|(_, Field)| Scalar(Field).is_some())
                .map(|(Name, _)| Name.width())
                .fold(0, usize::max);
            for (Name, Field) in Object {
                match Scalar(Field) {
                    Some(Shown) => {
                        let Gap = " ".repeat(Widest - Name.width() + GutterWidth);
                        Text.Row(vec![Dim(format!("{Pad}{Name}")), Plain(Gap), Plain(Shown)]);
                    }
                    None => {
                        Text.Row(vec![Dim(format!("{Pad}{Name}"))]);
                        Fields(Text, Field, Depth + 1);
                    }
                }
            }
        }
        Value::Array(Items) => {
            for Item in Items {
                match Scalar(Item) {
                    Some(Shown) => {
                        Text.Row(vec![Dim(format!("{Pad}- ")), Plain(Shown)]);
                    }
                    None => {
                        Text.Row(vec![Dim(format!("{Pad}-"))]);
                        Fields(Text, Item, Depth + 1);
                    }
                }
            }
        }
        Other => {
            // A scalar at the top is the whole record.
            if let Some(Shown) = Scalar(Other) {
                Text.Row(vec![Plain(format!("{Pad}{Shown}"))]);
            }
        }
    }
}

pub(crate) fn OptionalText(Field: &serde_json::Value) -> &str {
    Field.as_str().unwrap_or_default()
}
pub(crate) fn LabelOr<'a>(Field: &'a serde_json::Value, Absent: &'a str) -> &'a str {
    Field.as_str().unwrap_or(Absent)
}
pub(crate) fn ShownCount(Field: &serde_json::Value) -> u64 {
    Field.as_u64().unwrap_or(0)
}
pub(crate) fn FirstWord(Line: &str) -> (&str, &str) {
    Line.split_once(char::is_whitespace).unwrap_or((Line, ""))
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn WrappingBreaksAtSpacesAndWideCharactersAndKeepsRoles() {
        let Shown = |Row: &[Span], Limit| -> Vec<Vec<(String, Role)>> {
            Wrap(Row, Limit)
                .into_iter()
                .map(|Row| Row.into_iter().map(|Span| (Span.Text, Span.Role)).collect())
                .collect()
        };
        let Row = vec![Span("ab中文", Role::Accent), Dim("cd e\u{301}f")];
        assert_eq!(
            Shown(&Row, 4),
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
        let Words = Shown(&[Plain("list the capability abcdefghijkl")], 10);
        let Words: Vec<&str> = Words.iter().map(|Row| Row[0].0.as_str()).collect();
        assert_eq!(Words, ["list the ", "capability", "abcdefghij", "kl"]);
        // A wide character alone on a narrower row still takes a row.
        assert_eq!(Wrap(&[Plain("中中")], 1).len(), 2);
        assert_eq!(Wrap(&[], 10), [Row::new()]);
    }
    use serde_json::json;
    fn Shown(Row: &[Span]) -> String {
        Row.iter().map(|Span| Span.Text.as_str()).collect()
    }
    #[test]
    fn ColumnsStartAtTheSameDisplayColumnWithWideText() {
        let mut Table = Table::New(["会话".to_string(), "State".into(), "工作区".into()]);
        Table.Push(vec![
            vec![Plain("7c3576dc")],
            vec![Plain("活动中")],
            vec![Plain("项目")],
        ]);
        Table.Push(vec![
            vec![Plain("14")],
            vec![Plain("Closed")],
            vec![Plain("w")],
        ]);
        let Rows: Vec<String> = Table.Rows(None).iter().map(|Row| Shown(Row)).collect();
        let Column = |Row: &str, Text: &str| Row[..Row.find(Text).unwrap()].width();
        assert_eq!(Column(&Rows[0], "State"), 10);
        assert_eq!(Column(&Rows[1], "活动中"), 10);
        assert_eq!(Column(&Rows[2], "Closed"), 10);
        assert_eq!(Column(&Rows[0], "工作区"), 18);
        assert_eq!(Column(&Rows[1], "项目"), 18);
        assert_eq!(Column(&Rows[2], "w"), 18);
        // The last column is not padded.
        assert!(Rows.iter().all(|Row| !Row.ends_with(' ')));
    }
    #[test]
    fn TheFlexibleColumnIsCutToTheTerminalAndOthersAreKept() {
        let mut Table = Table::New(["ID".to_string(), "Text".into(), "State".into()]).Flexible(1);
        Table.Push(vec![
            vec![Plain("a")],
            vec![Plain("中文中文中文中文中文中文中文中文")],
            vec![Plain("Done")],
        ]);
        let Rows = Table.Rows(Some(30));
        let Line = Shown(&Rows[1]);
        assert!(Line.width() <= 30, "{Line}");
        assert!(Line.contains(CutMark) && Line.ends_with("Done"), "{Line}");
        // A terminal narrower than the other columns still shows them whole.
        let Narrow = Shown(&Table.Rows(Some(4))[1]);
        assert!(
            Narrow.ends_with("Done") && Narrow.starts_with('a'),
            "{Narrow}"
        );
    }
    #[test]
    fn SpansLoseControlCharactersAndLineBreaks() {
        assert_eq!(Span("a\u{1b}[31mb\nc\td", Role::Bad).Text, "a[31mb c d");
    }
    #[test]
    fn DetailLabelsArePaddedToTheWidest() {
        let mut Detail = Detail::default();
        Detail.Text("状态", "a").Text("Workspace", "b");
        let Rows: Vec<String> = Detail.Rows().iter().map(|Row| Shown(Row)).collect();
        assert_eq!(Rows, ["状态       a", "Workspace  b"]);
    }
    #[test]
    fn EveryStateWithANameHasAMarkAndOneStateHasOneMark() {
        let Locale = Locale::New("en");
        for Name in [
            "Active",
            "Completed",
            "Failed",
            "Closed",
            "AwaitingPermission",
            "Queued",
            "Paused",
            "ReconcileRequired",
        ] {
            assert!(StateMark(Name).is_some(), "{Name}");
        }
        assert_eq!(StateMark("Completed"), Some(("✓", Role::Good)));
        assert_eq!(Shown(&State(&Locale, "Completed")), "✓ Completed");
        assert_eq!(Shown(&State(&Locale, "novel")), "novel");
    }
    #[test]
    fn IdentifiersAreShortenedOnACharacterBoundary() {
        assert_eq!(ShortId("7c3576dc-4aec-48f1"), "7c3576dc");
        assert_eq!(ShortId("short"), "short");
        assert_eq!(ShortId("中文中文中文中文中文"), "中文中文中文中文");
    }
    #[test]
    fn RecordsShowFieldsNestedObjectsAndScalarLists() {
        let Text = Record(
            &json!({"Id":"a","Limits":{"Turns":4},"Tools":["Read","Grep"],"Runs":[{"Id":"r"}],"None":null}),
        );
        let Rows: Vec<String> = Text.Rows.iter().map(|Row| Shown(Row)).collect();
        assert_eq!(
            Rows,
            [
                "Id     a",
                "Limits",
                "  Turns  4",
                "Tools  Read, Grep",
                "Runs",
                "  -",
                "    Id  r",
                "None   —",
            ]
        );
    }
}
