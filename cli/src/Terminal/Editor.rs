//! Editing preserves original Unicode; offsets are extended-grapheme boundaries.
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;
pub const MAX_INPUT: usize = 65536;
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Buffer {
    pub text: String,
    pub cursor: usize,
}
#[derive(Clone, Default)]
pub struct Editor {
    pub buffer: Buffer,
    undo: Vec<Buffer>,
    redo: Vec<Buffer>,
}
impl Editor {
    pub fn new(text: String) -> Self {
        Self {
            buffer: Buffer {
                cursor: text.len(),
                text,
            },
            ..Self::default()
        }
    }
    fn checkpoint(&mut self) {
        self.undo.push(self.buffer.clone());
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
    pub fn insert(&mut self, text: &str) -> bool {
        if self.buffer.text.len().saturating_add(text.len()) > MAX_INPUT {
            return false;
        }
        if text.is_empty() {
            return true;
        }
        self.checkpoint();
        self.buffer.text.insert_str(self.buffer.cursor, text);
        self.buffer.cursor += text.len();
        // A newly inserted mark may join the next grapheme; never leave a split cursor.
        while self.buffer.cursor < self.buffer.text.len()
            && !self
                .buffer
                .text
                .grapheme_indices(true)
                .any(|(index, _)| index == self.buffer.cursor)
        {
            self.buffer.cursor += 1;
        }
        true
    }
    /// Replaces a range and leaves the cursor after the new text. False when it does not fit.
    pub(super) fn splice(&mut self, range: std::ops::Range<usize>, text: &str) -> bool {
        if range.is_empty() && text.is_empty() {
            return true;
        }
        if self.buffer.text.len() - range.len() + text.len() > MAX_INPUT {
            return false;
        }
        self.checkpoint();
        let cursor = range.start + text.len();
        self.buffer.text.replace_range(range, text);
        self.buffer.cursor = cursor;
        true
    }
    pub fn replace(&mut self, text: String) {
        if text.len() <= MAX_INPUT {
            self.checkpoint();
            self.buffer = Buffer {
                cursor: text.len(),
                text,
            };
        }
    }
    pub fn left(&mut self) {
        self.buffer.cursor = self.buffer.text[..self.buffer.cursor]
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(index, _)| index);
    }
    pub fn right(&mut self) {
        self.buffer.cursor += self.buffer.text[self.buffer.cursor..]
            .graphemes(true)
            .next()
            .map_or(0, str::len);
    }
    pub fn home(&mut self) {
        self.buffer.cursor = self.buffer.text[..self.buffer.cursor]
            .rfind('\n')
            .map_or(0, |index| index + 1);
    }
    pub fn end(&mut self) {
        // The last line ends where the text ends.
        self.buffer.cursor += self.buffer.text[self.buffer.cursor..]
            .find('\n')
            .unwrap_or(self.buffer.text.len() - self.buffer.cursor);
    }
    pub fn backspace(&mut self) {
        if self.buffer.cursor > 0 {
            self.checkpoint();
            let end = self.buffer.cursor;
            self.left();
            self.buffer.text.replace_range(self.buffer.cursor..end, "");
        }
    }
    pub fn delete(&mut self) {
        if self.buffer.cursor < self.buffer.text.len() {
            self.checkpoint();
            let start = self.buffer.cursor;
            self.right();
            self.buffer
                .text
                .replace_range(start..self.buffer.cursor, "");
            self.buffer.cursor = start;
        }
    }
    pub fn undo(&mut self) {
        if let Some(old) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.buffer, old));
        }
    }
    pub fn redo(&mut self) {
        if let Some(new) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.buffer, new));
        }
    }
    pub fn vertical(&mut self, down: bool, width: usize) {
        let rows = rows(&self.buffer.text, width);
        let (row, column) = position(&self.buffer.text, &rows, self.buffer.cursor);
        let next = if down {
            row.saturating_add(1).min(rows.len() - 1)
        } else {
            row.saturating_sub(1)
        };
        let range = &rows[next];
        let mut target = range.start;
        let mut cells = 0;
        for (offset, grapheme) in self.buffer.text[range.clone()].grapheme_indices(true) {
            if grapheme == "\n" {
                break;
            }
            let cellWidth = displayWidth(grapheme);
            if cells + cellWidth > column {
                break;
            }
            cells += cellWidth;
            target = range.start + offset + grapheme.len();
        }
        self.buffer.cursor = target;
    }
}
pub fn visible(text: &str) -> String {
    text.chars()
        .map(|character| {
            if character == '\t' {
                ' '
            } else if character.is_control() {
                '�'
            } else {
                character
            }
        })
        .collect()
}
pub fn displayWidth(grapheme: &str) -> usize {
    UnicodeWidthStr::width(visible(grapheme).as_str())
}
pub fn rows(text: &str, width: usize) -> Vec<std::ops::Range<usize>> {
    let width = width.max(1);
    let mut result = Vec::new();
    let mut start = 0;
    let mut cells = 0;
    for (index, grapheme) in text.grapheme_indices(true) {
        if grapheme == "\n" || grapheme == "\r\n" {
            result.push(start..index);
            start = index + grapheme.len();
            cells = 0;
            continue;
        }
        let cellWidth = displayWidth(grapheme);
        if cells > 0 && cells + cellWidth > width {
            result.push(start..index);
            start = index;
            cells = 0;
        }
        cells += cellWidth;
    }
    result.push(start..text.len());
    if cells >= width && !text.is_empty() {
        result.push(text.len()..text.len());
    }
    result
}
const FIRST_ROW: usize = 0;
pub fn position(text: &str, rows: &[std::ops::Range<usize>], cursor: usize) -> (usize, usize) {
    // The first row starts at offset zero, so every cursor has a row at or before it.
    let row = rows
        .iter()
        .rposition(|range| range.start <= cursor)
        .unwrap_or(FIRST_ROW);
    let start = rows[row].start;
    let end = cursor.min(rows[row].end);
    (
        row,
        text[start..end].graphemes(true).map(displayWidth).sum(),
    )
}
