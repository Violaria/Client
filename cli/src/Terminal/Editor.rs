//! Editing preserves original Unicode; offsets are extended-grapheme boundaries.
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;
pub const MaxInput: usize = 65536;
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Buffer {
    pub Text: String,
    pub Cursor: usize,
}
#[derive(Clone, Default)]
pub struct Editor {
    pub Buffer: Buffer,
    Undo: Vec<Buffer>,
    Redo: Vec<Buffer>,
}
impl Editor {
    pub fn New(Text: String) -> Self {
        Self {
            Buffer: Buffer {
                Cursor: Text.len(),
                Text,
            },
            ..Self::default()
        }
    }
    fn Checkpoint(&mut self) {
        self.Undo.push(self.Buffer.clone());
        if self.Undo.len() > 100 {
            self.Undo.remove(0);
        }
        self.Redo.clear();
    }
    pub fn Insert(&mut self, Text: &str) -> bool {
        if self.Buffer.Text.len().saturating_add(Text.len()) > MaxInput {
            return false;
        }
        if Text.is_empty() {
            return true;
        }
        self.Checkpoint();
        self.Buffer.Text.insert_str(self.Buffer.Cursor, Text);
        self.Buffer.Cursor += Text.len();
        // A newly inserted mark may join the next grapheme; never leave a split cursor.
        while self.Buffer.Cursor < self.Buffer.Text.len()
            && !self
                .Buffer
                .Text
                .grapheme_indices(true)
                .any(|(Index, _)| Index == self.Buffer.Cursor)
        {
            self.Buffer.Cursor += 1;
        }
        true
    }
    /// Replaces a range and leaves the cursor after the new text. False when it does not fit.
    pub(super) fn Splice(&mut self, Range: std::ops::Range<usize>, Text: &str) -> bool {
        if Range.is_empty() && Text.is_empty() {
            return true;
        }
        if self.Buffer.Text.len() - Range.len() + Text.len() > MaxInput {
            return false;
        }
        self.Checkpoint();
        let Cursor = Range.start + Text.len();
        self.Buffer.Text.replace_range(Range, Text);
        self.Buffer.Cursor = Cursor;
        true
    }
    pub fn Replace(&mut self, Text: String) {
        if Text.len() <= MaxInput {
            self.Checkpoint();
            self.Buffer = Buffer {
                Cursor: Text.len(),
                Text,
            };
        }
    }
    pub fn Left(&mut self) {
        self.Buffer.Cursor = self.Buffer.Text[..self.Buffer.Cursor]
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(Index, _)| Index);
    }
    pub fn Right(&mut self) {
        self.Buffer.Cursor += self.Buffer.Text[self.Buffer.Cursor..]
            .graphemes(true)
            .next()
            .map_or(0, str::len);
    }
    pub fn Home(&mut self) {
        self.Buffer.Cursor = self.Buffer.Text[..self.Buffer.Cursor]
            .rfind('\n')
            .map_or(0, |Index| Index + 1);
    }
    pub fn End(&mut self) {
        // The last line ends where the text ends.
        self.Buffer.Cursor += self.Buffer.Text[self.Buffer.Cursor..]
            .split('\n')
            .next()
            .expect("line at cursor")
            .len();
    }
    pub fn Backspace(&mut self) {
        if self.Buffer.Cursor > 0 {
            self.Checkpoint();
            let End = self.Buffer.Cursor;
            self.Left();
            self.Buffer.Text.replace_range(self.Buffer.Cursor..End, "");
        }
    }
    pub fn Delete(&mut self) {
        if self.Buffer.Cursor < self.Buffer.Text.len() {
            self.Checkpoint();
            let Start = self.Buffer.Cursor;
            self.Right();
            self.Buffer
                .Text
                .replace_range(Start..self.Buffer.Cursor, "");
            self.Buffer.Cursor = Start;
        }
    }
    pub fn Undo(&mut self) {
        if let Some(Old) = self.Undo.pop() {
            self.Redo.push(std::mem::replace(&mut self.Buffer, Old));
        }
    }
    pub fn Redo(&mut self) {
        if let Some(New) = self.Redo.pop() {
            self.Undo.push(std::mem::replace(&mut self.Buffer, New));
        }
    }
    pub fn Vertical(&mut self, Down: bool, Width: usize) {
        let Rows = Rows(&self.Buffer.Text, Width);
        let (Row, Column) = Position(&self.Buffer.Text, &Rows, self.Buffer.Cursor);
        let Next = if Down {
            Row.saturating_add(1).min(Rows.len() - 1)
        } else {
            Row.saturating_sub(1)
        };
        let Range = &Rows[Next];
        let mut Target = Range.start;
        let mut Cells = 0;
        for (Offset, Grapheme) in self.Buffer.Text[Range.clone()].grapheme_indices(true) {
            if Grapheme == "\n" {
                break;
            }
            let CellWidth = DisplayWidth(Grapheme);
            if Cells + CellWidth > Column {
                break;
            }
            Cells += CellWidth;
            Target = Range.start + Offset + Grapheme.len();
        }
        self.Buffer.Cursor = Target;
    }
}
pub fn Visible(Text: &str) -> String {
    Text.chars()
        .map(|Character| {
            if Character == '\t' {
                ' '
            } else if Character.is_control() {
                '�'
            } else {
                Character
            }
        })
        .collect()
}
pub fn DisplayWidth(Grapheme: &str) -> usize {
    UnicodeWidthStr::width(Visible(Grapheme).as_str())
}
pub fn Rows(Text: &str, Width: usize) -> Vec<std::ops::Range<usize>> {
    let Width = Width.max(1);
    let mut Result = Vec::new();
    let mut Start = 0;
    let mut Cells = 0;
    for (Index, Grapheme) in Text.grapheme_indices(true) {
        if Grapheme == "\n" || Grapheme == "\r\n" {
            Result.push(Start..Index);
            Start = Index + Grapheme.len();
            Cells = 0;
            continue;
        }
        let CellWidth = DisplayWidth(Grapheme);
        if Cells > 0 && Cells + CellWidth > Width {
            Result.push(Start..Index);
            Start = Index;
            Cells = 0;
        }
        Cells += CellWidth;
    }
    Result.push(Start..Text.len());
    if Cells >= Width && !Text.is_empty() {
        Result.push(Text.len()..Text.len());
    }
    Result
}
const FirstRow: usize = 0;
pub fn Position(Text: &str, Rows: &[std::ops::Range<usize>], Cursor: usize) -> (usize, usize) {
    // The first row starts at offset zero, so every cursor has a row at or before it.
    let Row = match Rows.iter().rposition(|Range| Range.start <= Cursor) {
        Some(Explicit) => Explicit,
        // An offscreen cursor is anchored to the first visible row.
        None => FirstRow,
    };
    let Start = Rows[Row].start;
    let End = Cursor.min(Rows[Row].end);
    (
        Row,
        Text[Start..End].graphemes(true).map(DisplayWidth).sum(),
    )
}
