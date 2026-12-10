//! Vim keys in the message input.
use super::Editor::Editor;
use crossterm::event::{KeyCode, KeyEvent};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// The largest count a command takes.
const COUNT: usize = 1000;
#[derive(Default)]
pub struct Vim {
    pub normal: bool,
    /// The keys of a command that is not complete yet.
    pending: String,
    /// The text last deleted or yanked, and whether it is whole lines.
    register: (String, bool),
}
/// A command of normal mode.
#[derive(Debug, PartialEq)]
struct Typed {
    operator: Option<char>,
    count: Option<usize>,
    /// The motion, or the command when there is no operator.
    key: char,
    /// The character a `f`, `t`, `F`, `T`, `g`, `i` or `r` key takes.
    target: Option<char>,
}
/// Reads the keys of a command; `Err` when they can form none, `Ok(None)` when more are needed.
fn typed(keys: &str) -> Result<Option<Typed>, ()> {
    let mut rest = keys.chars().peekable();
    let mut operator = None;
    let mut count: Option<usize> = None;
    let key = loop {
        let Some(key) = rest.next() else {
            return Ok(None);
        };
        match key {
            '0' if count.is_none() => break key,
            '0'..='9' => {
                let digit = key as usize - '0' as usize;
                let before = match count {
                    Some(count) => count,
                    None => 0,
                };
                count = Some((before * 10 + digit).min(COUNT));
            }
            'd' | 'c' | 'y' if operator.is_none() => operator = Some(key),
            _ => break key,
        }
    };
    let takesTarget = match key {
        'f' | 't' | 'F' | 'T' | 'g' => true,
        'r' => operator.is_none(),
        'i' => operator.is_some(),
        _ => false,
    };
    let target = if takesTarget {
        match rest.next() {
            Some(target) => Some(target),
            None => return Ok(None),
        }
    } else {
        None
    };
    if rest.next().is_some()
        || (key == 'g' && target != Some('g'))
        || (key == 'i' && operator.is_some() && target != Some('w'))
    {
        return Err(());
    }
    Ok(Some(Typed {
        operator,
        count,
        key,
        target,
    }))
}

#[derive(PartialEq, Clone, Copy)]
enum Class {
    Blank,
    Word,
    Mark,
}
fn class(grapheme: &str) -> Class {
    match grapheme.chars().next() {
        Some(letter) if letter.is_alphanumeric() || letter == '_' => Class::Word,
        Some(letter) if !letter.is_whitespace() => Class::Mark,
        _ => Class::Blank,
    }
}
fn classAt(text: &str, at: usize) -> Option<Class> {
    text[at..].graphemes(true).next().map(class)
}
fn after(text: &str, at: usize) -> usize {
    at + text[at..].graphemes(true).next().map_or(0, str::len)
}
fn before(text: &str, at: usize) -> usize {
    text[..at]
        .grapheme_indices(true)
        .next_back()
        .map_or(0, |(index, _)| index)
}
fn lineStart(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |index| index + 1)
}
fn lineEnd(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |index| at + index)
}
fn firstWord(text: &str, at: usize) -> usize {
    let start = lineStart(text, at);
    let line = &text[start..lineEnd(text, at)];
    start
        + line
            .find(|letter: char| !letter.is_whitespace())
            .unwrap_or_else(|| line.len())
}
/// Where the next word starts.
fn wordAfter(text: &str, mut at: usize) -> usize {
    let first = classAt(text, at);
    while at < text.len() && first != Some(Class::Blank) && classAt(text, at) == first {
        at = after(text, at);
    }
    while classAt(text, at) == Some(Class::Blank) {
        at = after(text, at);
    }
    at
}
/// Where this word starts, or the one before it.
fn wordBefore(text: &str, at: usize) -> usize {
    let mut at = before(text, at);
    while at > 0 && classAt(text, at) == Some(Class::Blank) {
        at = before(text, at);
    }
    let here = classAt(text, at);
    while at > 0 && classAt(text, before(text, at)) == here {
        at = before(text, at);
    }
    at
}
/// The last character of this word, or of the next one.
fn wordEnd(text: &str, at: usize) -> usize {
    let mut at = after(text, at);
    while classAt(text, at) == Some(Class::Blank) {
        at = after(text, at);
    }
    let here = classAt(text, at);
    while after(text, at) < text.len() && classAt(text, after(text, at)) == here {
        at = after(text, at);
    }
    at.min(text.len())
}
/// The word under the cursor.
fn word(text: &str, at: usize) -> Range<usize> {
    let here = classAt(text, at);
    let (start, end) = (lineStart(text, at), lineEnd(text, at));
    let (mut from, mut to) = (at, at);
    while from > start && classAt(text, before(text, from)) == here {
        from = before(text, from);
    }
    while to < end && classAt(text, to) == here {
        to = after(text, to);
    }
    from..to
}
/// The place `key` finds `wanted` on the line, `count` times.
fn found(text: &str, at: usize, key: char, wanted: char, count: usize) -> Option<usize> {
    let start = lineStart(text, at);
    let end = lineEnd(text, at);
    let is = |(_, grapheme): &(usize, &str)| grapheme.starts_with(wanted);
    if matches!(key, 'f' | 't') {
        let from = after(text, at).min(end);
        let (index, _) = text[from..end]
            .grapheme_indices(true)
            .filter(is)
            .nth(count - 1)?;
        let place = from + index;
        Some(if key == 't' {
            before(text, place)
        } else {
            place
        })
    } else {
        let (index, _) = text[start..at]
            .grapheme_indices(true)
            .rev()
            .filter(is)
            .nth(count - 1)?;
        let place = start + index;
        Some(if key == 'T' {
            after(text, place)
        } else {
            place
        })
    }
}
/// What a motion covers when an operator takes it.
enum Reach {
    /// Up to the place.
    Until(usize),
    /// Up to the place and the character at it.
    Through(usize),
    /// The lines from the cursor to the place.
    Lines(usize),
}
fn motion(text: &str, at: usize, typed: &Typed, count: usize) -> Option<Reach> {
    let repeat = |step: fn(&str, usize) -> usize| (0..count).fold(at, |at, _| step(text, at));
    Some(match typed.key {
        'h' => Reach::Until(repeat(before).max(lineStart(text, at))),
        'l' | ' ' => Reach::Until(repeat(after).min(lineEnd(text, at))),
        '0' => Reach::Until(lineStart(text, at)),
        '^' => Reach::Until(firstWord(text, at)),
        '$' => Reach::Until(lineEnd(text, at)),
        'w' => Reach::Until(repeat(wordAfter)),
        'b' => Reach::Until(repeat(wordBefore)),
        'e' => Reach::Through(repeat(wordEnd)),
        'f' | 't' => Reach::Through(found(text, at, typed.key, typed.target?, count)?),
        'F' | 'T' => Reach::Until(found(text, at, typed.key, typed.target?, count)?),
        'g' => Reach::Lines(0),
        'G' => Reach::Lines(text.len()),
        'j' => Reach::Lines((0..count).fold(at, |at, _| after(text, lineEnd(text, at)))),
        'k' => Reach::Lines((0..count).fold(at, |at, _| before(text, lineStart(text, at)))),
        _ => return None,
    })
}
/// Whole lines between two places, with their line ends.
fn lines(text: &str, one: usize, other: usize) -> Range<usize> {
    let end = lineEnd(text, one.max(other));
    lineStart(text, one.min(other))..after(text, end)
}

impl Vim {
    /// Takes a key of the input; false when the key has its ordinary meaning.
    pub fn key(&mut self, editor: &mut Editor, key: KeyEvent, width: usize) -> bool {
        if key.code == KeyCode::Esc {
            let idle = self.normal && self.pending.is_empty();
            self.pending.clear();
            if !self.normal {
                self.normal = true;
                let cursor = editor.buffer.cursor;
                let start = lineStart(&editor.buffer.text, cursor);
                editor.buffer.cursor = before(&editor.buffer.text, cursor).max(start);
            }
            return !idle;
        }
        if !self.normal {
            return false;
        }
        match key.code {
            KeyCode::Char(letter) => self.pending.push(letter),
            KeyCode::Backspace => {
                editor.left();
                return true;
            }
            _ => {
                self.pending.clear();
                return false;
            }
        }
        match typed(&self.pending) {
            Ok(None) => {}
            Err(()) => self.pending.clear(),
            Ok(Some(typed)) => {
                self.pending.clear();
                self.run(editor, &typed, width);
                if self.normal {
                    settle(editor);
                }
            }
        }
        true
    }
    fn run(&mut self, editor: &mut Editor, typed: &Typed, width: usize) {
        let count = match typed.count {
            Some(count) => count,
            None => 1,
        };
        match typed.operator {
            Some(operator) => self.operate(editor, operator, typed, count),
            None => self.plain(editor, typed, count, width),
        }
    }
    /// Removes a range into the register.
    fn cut(&mut self, editor: &mut Editor, range: Range<usize>, whole: bool) {
        self.keep(editor, &range, whole);
        let at = range.start;
        editor.splice(range, "");
        editor.buffer.cursor = at.min(editor.buffer.text.len());
    }
    fn keep(&mut self, editor: &Editor, range: &Range<usize>, whole: bool) {
        let mut text = editor.buffer.text[range.clone()].to_owned();
        if whole && !text.ends_with('\n') {
            text.push('\n');
        }
        self.register = (text, whole);
    }
    fn operate(&mut self, editor: &mut Editor, operator: char, typed: &Typed, count: usize) {
        let text = &editor.buffer.text;
        let at = editor.buffer.cursor;
        let mut whole = false;
        let range = if typed.key == operator {
            whole = true;
            let last = (1..count).fold(at, |at, _| after(text, lineEnd(text, at)));
            lines(text, at, last)
        } else if typed.key == 'i' {
            word(text, at)
        } else {
            // Changing a word leaves the blank after it.
            let end = Typed {
                operator: None,
                count: None,
                key: 'e',
                target: None,
            };
            let onWord = classAt(text, at).is_some_and(|class| class != Class::Blank);
            let taken = if operator == 'c' && typed.key == 'w' && onWord {
                motion(text, before(text, at).max(at), &end, count)
            } else {
                motion(text, at, typed, count)
            };
            match taken {
                None => return,
                Some(Reach::Lines(place)) => {
                    whole = true;
                    lines(text, at, place)
                }
                Some(Reach::Through(place)) => at..after(text, place),
                Some(Reach::Until(mut place)) => {
                    // A word motion stays on the line it starts on.
                    if typed.key == 'w' && place > lineEnd(text, at) && at < lineEnd(text, at) {
                        place = lineEnd(text, at);
                    }
                    at.min(place)..at.max(place)
                }
            }
        };
        match operator {
            'y' => {
                self.keep(editor, &range, whole);
                editor.buffer.cursor = range.start;
            }
            'c' => {
                // The emptied line stays.
                let mut range = range;
                if whole && editor.buffer.text[range.clone()].ends_with('\n') {
                    range.end -= 1;
                }
                self.cut(editor, range, whole);
                self.normal = false;
            }
            _ => {
                let start = range.start;
                // Deleting the last line takes the line end before it.
                let mut range = range;
                if whole && range.end == editor.buffer.text.len() && start > 0 {
                    self.keep(editor, &range, true);
                    range.start -= 1;
                    let at = range.start;
                    editor.splice(range, "");
                    editor.buffer.cursor = lineStart(&editor.buffer.text, at);
                } else {
                    self.cut(editor, range, whole);
                }
            }
        }
    }
    fn plain(&mut self, editor: &mut Editor, typed: &Typed, count: usize, width: usize) {
        let text = &editor.buffer.text;
        let at = editor.buffer.cursor;
        let end = lineEnd(text, at);
        match typed.key {
            'i' => self.normal = false,
            'a' => {
                editor.buffer.cursor = after(text, at).min(end);
                self.normal = false;
            }
            'I' => {
                editor.buffer.cursor = firstWord(text, at);
                self.normal = false;
            }
            'A' => {
                editor.buffer.cursor = end;
                self.normal = false;
            }
            'o' => {
                editor.splice(end..end, "\n");
                editor.buffer.cursor = end + 1;
                self.normal = false;
            }
            'O' => {
                let start = lineStart(text, at);
                editor.splice(start..start, "\n");
                editor.buffer.cursor = start;
                self.normal = false;
            }
            'x' | 's' => {
                let to = (0..count).fold(at, |at, _| after(text, at)).min(end);
                self.cut(editor, at..to, false);
                self.normal = typed.key == 'x';
            }
            'X' => {
                let from = (0..count)
                    .fold(at, |at, _| before(text, at))
                    .max(lineStart(text, at));
                self.cut(editor, from..at, false);
            }
            'D' | 'C' => {
                self.cut(editor, at..end, false);
                self.normal = typed.key == 'D';
            }
            'r' => {
                if let Some(letter) = typed.target
                    && at < end
                {
                    let to = after(text, at);
                    editor.splice(at..to, &letter.to_string());
                    editor.buffer.cursor = at;
                }
            }
            'p' | 'P' => self.put(editor, typed.key == 'p', count),
            'u' => (0..count).for_each(|_| editor.undo()),
            'j' | 'k' => (0..count).for_each(|_| editor.vertical(typed.key == 'j', width)),
            'g' => editor.buffer.cursor = firstWord(text, 0),
            'G' => editor.buffer.cursor = firstWord(text, text.len()),
            _ => {
                if let Some(Reach::Until(place) | Reach::Through(place) | Reach::Lines(place)) =
                    motion(text, at, typed, count)
                {
                    editor.buffer.cursor = place;
                }
            }
        }
    }
    fn put(&mut self, editor: &mut Editor, below: bool, count: usize) {
        let (text, whole) = &self.register;
        let held = &editor.buffer.text;
        let at = editor.buffer.cursor;
        if text.is_empty() {
            return;
        }
        let mut put = text.repeat(count);
        if !whole {
            let at = if below {
                after(held, at).min(lineEnd(held, at))
            } else {
                at
            };
            if editor.splice(at..at, &put) {
                editor.buffer.cursor = before(&editor.buffer.text, at + put.len());
            }
            return;
        }
        let (place, cursor) = if !below {
            let start = lineStart(held, at);
            (start, start)
        } else if lineEnd(held, at) == held.len() {
            // Below the last line, which has no line end of its own.
            put.pop();
            put.insert(0, '\n');
            (held.len(), held.len() + 1)
        } else {
            let next = lineEnd(held, at) + 1;
            (next, next)
        };
        if editor.splice(place..place, &put) {
            editor.buffer.cursor = cursor;
        }
    }
}
/// In normal mode the cursor is on a character, unless its line is empty.
fn settle(editor: &mut Editor) {
    let text = &editor.buffer.text;
    let at = editor.buffer.cursor;
    let start = lineStart(text, at);
    if at == lineEnd(text, at) && at > start {
        editor.buffer.cursor = before(text, at);
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    /// The text and cursor after the keys, starting in normal mode at the start of the text.
    fn after(text: &str, keys: &str) -> (String, usize) {
        let mut editor = Editor::new(text.into());
        editor.buffer.cursor = 0;
        let mut vim = Vim {
            normal: true,
            ..Vim::default()
        };
        for letter in keys.chars() {
            let code = if letter == '\x1b' {
                KeyCode::Esc
            } else {
                KeyCode::Char(letter)
            };
            if !vim.key(&mut editor, KeyEvent::from(code), 80) {
                assert!(!vim.normal, "{letter} was not taken in normal mode");
                assert!(editor.insert(&letter.to_string()));
            }
        }
        (editor.buffer.text, editor.buffer.cursor)
    }
    #[test]
    fn motionsMoveByWordLineAndCharacter() {
        for (keys, cursor) in [
            ("w", 4),
            ("ww", 5),
            ("3w", 9),
            ("e", 2),
            ("$", 12),
            ("$b", 9),
            ("fa", 5),
            ("ta", 4),
            ("j", 14),
            ("G", 14),
            ("jgg", 0),
            ("l$0", 0),
            ("10l", 10),
        ] {
            let (_, found) = after("one .and word\nnext", keys);
            assert_eq!(found, cursor, "{keys}");
        }
    }
    #[test]
    fn operatorsTakeMotionsCountsAndLines() {
        for (text, keys, expected) in [
            ("one two three", "dw", "two three"),
            ("one two three", "d2w", "three"),
            ("one two", "cwnew\x1b", "new two"),
            ("one two", "wdiw", "one "),
            ("one two", "wD", "one "),
            ("one two", "dfw", "o"),
            ("one", "xp", "noe"),
            ("one", "ra", "ane"),
            ("one\ntwo\nthree", "dd", "two\nthree"),
            ("one\ntwo\nthree", "dj", "three"),
            ("one\ntwo", "jdd", "one"),
            ("one\ntwo", "yyp", "one\none\ntwo"),
            ("one\ntwo", "jyyp", "one\ntwo\ntwo"),
            ("one\ntwo", "ddp", "two\none"),
            ("one\ntwo", "ccnew\x1b", "new\ntwo"),
            ("one", "onew\x1b", "one\nnew"),
            ("one", "Onew\x1b", "new\none"),
            ("one", "A!\x1b", "one!"),
            ("one", "xxu", "ne"),
            ("one two", "dzw", "one two"),
            ("\u{4e2d}\u{6587} x", "x", "\u{6587} x"),
            ("", "xddwbe", ""),
        ] {
            assert_eq!(after(text, keys).0, expected, "{text:?} {keys:?}");
        }
    }
}
