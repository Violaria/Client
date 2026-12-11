//! Vim keys in the message input.
use super::Editor::Editor;
use crossterm::event::{KeyCode, KeyEvent};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// The largest count a command takes.
const CountLimit: usize = 1000;
#[derive(Default)]
pub struct Vim {
    pub Normal: bool,
    /// The keys of a command that is not complete yet.
    Pending: String,
    /// The text last deleted or yanked, and whether it is whole lines.
    Register: (String, bool),
}
/// A command of normal mode.
#[derive(Debug, PartialEq)]
struct Typed {
    Operator: Option<char>,
    Count: Option<usize>,
    /// The motion, or the command when there is no operator.
    Key: char,
    /// The character a `f`, `T`, `F`, `T`, `g`, `i` or `r` key takes.
    Target: Option<char>,
}
/// Reads the keys of a command; `Err` when they can form none, `Ok(None)` when more are needed.
fn Typed(Keys: &str) -> Result<Option<Typed>, ()> {
    let mut Rest = Keys.chars().peekable();
    let mut Operator = None;
    let mut Count: Option<usize> = None;
    let Key = loop {
        let Some(Key) = Rest.next() else {
            return Ok(None);
        };
        match Key {
            '0' if Count.is_none() => break Key,
            '0'..='9' => {
                let Digit = Key as usize - '0' as usize;
                let Before = match Count {
                    Some(Count) => Count,
                    None => 0,
                };
                Count = Some((Before * 10 + Digit).min(CountLimit));
            }
            'd' | 'c' | 'y' if Operator.is_none() => Operator = Some(Key),
            _ => break Key,
        }
    };
    let TakesTarget = match Key {
        'f' | 't' | 'F' | 'T' | 'g' => true,
        'r' => Operator.is_none(),
        'i' => Operator.is_some(),
        _ => false,
    };
    let Target = if TakesTarget {
        match Rest.next() {
            Some(Target) => Some(Target),
            None => return Ok(None),
        }
    } else {
        None
    };
    if Rest.next().is_some()
        || (Key == 'g' && Target != Some('g'))
        || (Key == 'i' && Operator.is_some() && Target != Some('w'))
    {
        return Err(());
    }
    Ok(Some(Typed {
        Operator,
        Count,
        Key,
        Target,
    }))
}

#[derive(PartialEq, Clone, Copy)]
enum Class {
    Blank,
    Word,
    Mark,
}
fn Class(Grapheme: &str) -> Class {
    match Grapheme.chars().next() {
        Some(Letter) if Letter.is_alphanumeric() || Letter == '_' => Class::Word,
        Some(Letter) if !Letter.is_whitespace() => Class::Mark,
        _ => Class::Blank,
    }
}
fn ClassAt(Text: &str, At: usize) -> Option<Class> {
    Text[At..].graphemes(true).next().map(Class)
}
fn After(Text: &str, At: usize) -> usize {
    At + Text[At..].graphemes(true).next().map_or(0, str::len)
}
fn Before(Text: &str, At: usize) -> usize {
    Text[..At]
        .grapheme_indices(true)
        .next_back()
        .map_or(0, |(Index, _)| Index)
}
fn LineStart(Text: &str, At: usize) -> usize {
    Text[..At].rfind('\n').map_or(0, |Index| Index + 1)
}
fn LineEnd(Text: &str, At: usize) -> usize {
    Text[At..].find('\n').map_or(Text.len(), |Index| At + Index)
}
fn FirstWord(Text: &str, At: usize) -> usize {
    let Start = LineStart(Text, At);
    let Line = &Text[Start..LineEnd(Text, At)];
    Start
        + Line
            .find(|Letter: char| !Letter.is_whitespace())
            .unwrap_or_else(|| Line.len())
}
/// Where the next word starts.
fn WordAfter(Text: &str, mut At: usize) -> usize {
    let First = ClassAt(Text, At);
    while At < Text.len() && First != Some(Class::Blank) && ClassAt(Text, At) == First {
        At = After(Text, At);
    }
    while ClassAt(Text, At) == Some(Class::Blank) {
        At = After(Text, At);
    }
    At
}
/// Where this word starts, or the one before it.
fn WordBefore(Text: &str, At: usize) -> usize {
    let mut At = Before(Text, At);
    while At > 0 && ClassAt(Text, At) == Some(Class::Blank) {
        At = Before(Text, At);
    }
    let Here = ClassAt(Text, At);
    while At > 0 && ClassAt(Text, Before(Text, At)) == Here {
        At = Before(Text, At);
    }
    At
}
/// The last character of this word, or of the next one.
fn WordEnd(Text: &str, At: usize) -> usize {
    let mut At = After(Text, At);
    while ClassAt(Text, At) == Some(Class::Blank) {
        At = After(Text, At);
    }
    let Here = ClassAt(Text, At);
    while After(Text, At) < Text.len() && ClassAt(Text, After(Text, At)) == Here {
        At = After(Text, At);
    }
    At.min(Text.len())
}
/// The word under the cursor.
fn Word(Text: &str, At: usize) -> Range<usize> {
    let Here = ClassAt(Text, At);
    let (Start, End) = (LineStart(Text, At), LineEnd(Text, At));
    let (mut From, mut To) = (At, At);
    while From > Start && ClassAt(Text, Before(Text, From)) == Here {
        From = Before(Text, From);
    }
    while To < End && ClassAt(Text, To) == Here {
        To = After(Text, To);
    }
    From..To
}
/// The place `key` finds `wanted` on the line, `count` times.
fn Found(Text: &str, At: usize, Key: char, Wanted: char, Count: usize) -> Option<usize> {
    let Start = LineStart(Text, At);
    let End = LineEnd(Text, At);
    let Is = |(_, Grapheme): &(usize, &str)| Grapheme.starts_with(Wanted);
    if matches!(Key, 'f' | 't') {
        let From = After(Text, At).min(End);
        let (Index, _) = Text[From..End]
            .grapheme_indices(true)
            .filter(Is)
            .nth(Count - 1)?;
        let Place = From + Index;
        Some(if Key == 't' {
            Before(Text, Place)
        } else {
            Place
        })
    } else {
        let (Index, _) = Text[Start..At]
            .grapheme_indices(true)
            .rev()
            .filter(Is)
            .nth(Count - 1)?;
        let Place = Start + Index;
        Some(if Key == 'T' {
            After(Text, Place)
        } else {
            Place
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
fn Motion(Text: &str, At: usize, Typed: &Typed, Count: usize) -> Option<Reach> {
    let Repeat = |Step: fn(&str, usize) -> usize| (0..Count).fold(At, |At, _| Step(Text, At));
    Some(match Typed.Key {
        'h' => Reach::Until(Repeat(Before).max(LineStart(Text, At))),
        'l' | ' ' => Reach::Until(Repeat(After).min(LineEnd(Text, At))),
        '0' => Reach::Until(LineStart(Text, At)),
        '^' => Reach::Until(FirstWord(Text, At)),
        '$' => Reach::Until(LineEnd(Text, At)),
        'w' => Reach::Until(Repeat(WordAfter)),
        'b' => Reach::Until(Repeat(WordBefore)),
        'e' => Reach::Through(Repeat(WordEnd)),
        'f' | 't' => Reach::Through(Found(Text, At, Typed.Key, Typed.Target?, Count)?),
        'F' | 'T' => Reach::Until(Found(Text, At, Typed.Key, Typed.Target?, Count)?),
        'g' => Reach::Lines(0),
        'G' => Reach::Lines(Text.len()),
        'j' => Reach::Lines((0..Count).fold(At, |At, _| After(Text, LineEnd(Text, At)))),
        'k' => Reach::Lines((0..Count).fold(At, |At, _| Before(Text, LineStart(Text, At)))),
        _ => return None,
    })
}
/// Whole lines between two places, with their line ends.
fn Lines(Text: &str, One: usize, Other: usize) -> Range<usize> {
    let End = LineEnd(Text, One.max(Other));
    LineStart(Text, One.min(Other))..After(Text, End)
}

impl Vim {
    /// Takes a key of the input; false when the key has its ordinary meaning.
    pub fn Key(&mut self, Editor: &mut Editor, Key: KeyEvent, Width: usize) -> bool {
        if Key.code == KeyCode::Esc {
            let Idle = self.Normal && self.Pending.is_empty();
            self.Pending.clear();
            if !self.Normal {
                self.Normal = true;
                let Cursor = Editor.Buffer.Cursor;
                let Start = LineStart(&Editor.Buffer.Text, Cursor);
                Editor.Buffer.Cursor = Before(&Editor.Buffer.Text, Cursor).max(Start);
            }
            return !Idle;
        }
        if !self.Normal {
            return false;
        }
        match Key.code {
            KeyCode::Char(Letter) => self.Pending.push(Letter),
            KeyCode::Backspace => {
                Editor.Left();
                return true;
            }
            _ => {
                self.Pending.clear();
                return false;
            }
        }
        match Typed(&self.Pending) {
            Ok(None) => {}
            Err(()) => self.Pending.clear(),
            Ok(Some(Typed)) => {
                self.Pending.clear();
                self.Run(Editor, &Typed, Width);
                if self.Normal {
                    Settle(Editor);
                }
            }
        }
        true
    }
    fn Run(&mut self, Editor: &mut Editor, Typed: &Typed, Width: usize) {
        let Count = match Typed.Count {
            Some(Count) => Count,
            None => 1,
        };
        match Typed.Operator {
            Some(Operator) => self.Operate(Editor, Operator, Typed, Count),
            None => self.Plain(Editor, Typed, Count, Width),
        }
    }
    /// Removes a range into the register.
    fn Cut(&mut self, Editor: &mut Editor, Range: Range<usize>, Whole: bool) {
        self.Keep(Editor, &Range, Whole);
        let At = Range.start;
        Editor.Splice(Range, "");
        Editor.Buffer.Cursor = At.min(Editor.Buffer.Text.len());
    }
    fn Keep(&mut self, Editor: &Editor, Range: &Range<usize>, Whole: bool) {
        let mut Text = Editor.Buffer.Text[Range.clone()].to_owned();
        if Whole && !Text.ends_with('\n') {
            Text.push('\n');
        }
        self.Register = (Text, Whole);
    }
    fn Operate(&mut self, Editor: &mut Editor, Operator: char, Typed: &Typed, Count: usize) {
        let Text = &Editor.Buffer.Text;
        let At = Editor.Buffer.Cursor;
        let mut Whole = false;
        let Range = if Typed.Key == Operator {
            Whole = true;
            let Last = (1..Count).fold(At, |At, _| After(Text, LineEnd(Text, At)));
            Lines(Text, At, Last)
        } else if Typed.Key == 'i' {
            Word(Text, At)
        } else {
            // Changing a word leaves the blank after it.
            let End = Typed {
                Operator: None,
                Count: None,
                Key: 'e',
                Target: None,
            };
            let OnWord = ClassAt(Text, At).is_some_and(|Class| Class != Class::Blank);
            let Taken = if Operator == 'c' && Typed.Key == 'w' && OnWord {
                Motion(Text, Before(Text, At).max(At), &End, Count)
            } else {
                Motion(Text, At, Typed, Count)
            };
            match Taken {
                None => return,
                Some(Reach::Lines(Place)) => {
                    Whole = true;
                    Lines(Text, At, Place)
                }
                Some(Reach::Through(Place)) => At..After(Text, Place),
                Some(Reach::Until(mut Place)) => {
                    // A word motion stays on the line it starts on.
                    if Typed.Key == 'w' && Place > LineEnd(Text, At) && At < LineEnd(Text, At) {
                        Place = LineEnd(Text, At);
                    }
                    At.min(Place)..At.max(Place)
                }
            }
        };
        match Operator {
            'y' => {
                self.Keep(Editor, &Range, Whole);
                Editor.Buffer.Cursor = Range.start;
            }
            'c' => {
                // The emptied line stays.
                let mut Range = Range;
                if Whole && Editor.Buffer.Text[Range.clone()].ends_with('\n') {
                    Range.end -= 1;
                }
                self.Cut(Editor, Range, Whole);
                self.Normal = false;
            }
            _ => {
                let Start = Range.start;
                // Deleting the last line takes the line end before it.
                let mut Range = Range;
                if Whole && Range.end == Editor.Buffer.Text.len() && Start > 0 {
                    self.Keep(Editor, &Range, true);
                    Range.start -= 1;
                    let At = Range.start;
                    Editor.Splice(Range, "");
                    Editor.Buffer.Cursor = LineStart(&Editor.Buffer.Text, At);
                } else {
                    self.Cut(Editor, Range, Whole);
                }
            }
        }
    }
    fn Plain(&mut self, Editor: &mut Editor, Typed: &Typed, Count: usize, Width: usize) {
        let Text = &Editor.Buffer.Text;
        let At = Editor.Buffer.Cursor;
        let End = LineEnd(Text, At);
        match Typed.Key {
            'i' => self.Normal = false,
            'a' => {
                Editor.Buffer.Cursor = After(Text, At).min(End);
                self.Normal = false;
            }
            'I' => {
                Editor.Buffer.Cursor = FirstWord(Text, At);
                self.Normal = false;
            }
            'A' => {
                Editor.Buffer.Cursor = End;
                self.Normal = false;
            }
            'o' => {
                Editor.Splice(End..End, "\n");
                Editor.Buffer.Cursor = End + 1;
                self.Normal = false;
            }
            'O' => {
                let Start = LineStart(Text, At);
                Editor.Splice(Start..Start, "\n");
                Editor.Buffer.Cursor = Start;
                self.Normal = false;
            }
            'x' | 's' => {
                let To = (0..Count).fold(At, |At, _| After(Text, At)).min(End);
                self.Cut(Editor, At..To, false);
                self.Normal = Typed.Key == 'x';
            }
            'X' => {
                let From = (0..Count)
                    .fold(At, |At, _| Before(Text, At))
                    .max(LineStart(Text, At));
                self.Cut(Editor, From..At, false);
            }
            'D' | 'C' => {
                self.Cut(Editor, At..End, false);
                self.Normal = Typed.Key == 'D';
            }
            'r' => {
                if let Some(Letter) = Typed.Target
                    && At < End
                {
                    let To = After(Text, At);
                    Editor.Splice(At..To, &Letter.to_string());
                    Editor.Buffer.Cursor = At;
                }
            }
            'p' | 'P' => self.Put(Editor, Typed.Key == 'p', Count),
            'u' => (0..Count).for_each(|_| Editor.Undo()),
            'j' | 'k' => (0..Count).for_each(|_| Editor.Vertical(Typed.Key == 'j', Width)),
            'g' => Editor.Buffer.Cursor = FirstWord(Text, 0),
            'G' => Editor.Buffer.Cursor = FirstWord(Text, Text.len()),
            _ => {
                if let Some(Reach::Until(Place) | Reach::Through(Place) | Reach::Lines(Place)) =
                    Motion(Text, At, Typed, Count)
                {
                    Editor.Buffer.Cursor = Place;
                }
            }
        }
    }
    fn Put(&mut self, Editor: &mut Editor, Below: bool, Count: usize) {
        let (Text, Whole) = &self.Register;
        let Held = &Editor.Buffer.Text;
        let At = Editor.Buffer.Cursor;
        if Text.is_empty() {
            return;
        }
        let mut Put = Text.repeat(Count);
        if !Whole {
            let At = if Below {
                After(Held, At).min(LineEnd(Held, At))
            } else {
                At
            };
            if Editor.Splice(At..At, &Put) {
                Editor.Buffer.Cursor = Before(&Editor.Buffer.Text, At + Put.len());
            }
            return;
        }
        let (Place, Cursor) = if !Below {
            let Start = LineStart(Held, At);
            (Start, Start)
        } else if LineEnd(Held, At) == Held.len() {
            // Below the last line, which has no line end of its own.
            Put.pop();
            Put.insert(0, '\n');
            (Held.len(), Held.len() + 1)
        } else {
            let Next = LineEnd(Held, At) + 1;
            (Next, Next)
        };
        if Editor.Splice(Place..Place, &Put) {
            Editor.Buffer.Cursor = Cursor;
        }
    }
}
/// In normal mode the cursor is on a character, unless its line is empty.
fn Settle(Editor: &mut Editor) {
    let Text = &Editor.Buffer.Text;
    let At = Editor.Buffer.Cursor;
    let Start = LineStart(Text, At);
    if At == LineEnd(Text, At) && At > Start {
        Editor.Buffer.Cursor = Before(Text, At);
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    /// The text and cursor after the keys, starting in normal mode at the start of the text.
    fn After(Text: &str, Keys: &str) -> (String, usize) {
        let mut Editor = Editor::New(Text.into());
        Editor.Buffer.Cursor = 0;
        let mut Vim = Vim {
            Normal: true,
            ..Vim::default()
        };
        for Letter in Keys.chars() {
            let Code = if Letter == '\x1b' {
                KeyCode::Esc
            } else {
                KeyCode::Char(Letter)
            };
            if !Vim.Key(&mut Editor, KeyEvent::from(Code), 80) {
                assert!(!Vim.Normal, "{Letter} was not taken in normal mode");
                assert!(Editor.Insert(&Letter.to_string()));
            }
        }
        (Editor.Buffer.Text, Editor.Buffer.Cursor)
    }
    #[test]
    fn MotionsMoveByWordLineAndCharacter() {
        for (Keys, Cursor) in [
            ("W", 4),
            ("ww", 5),
            ("3w", 9),
            ("E", 2),
            ("$", 12),
            ("$b", 9),
            ("Fa", 5),
            ("Ta", 4),
            ("J", 14),
            ("G", 14),
            ("Jgg", 0),
            ("l$0", 0),
            ("10l", 10),
        ] {
            let (_, Found) = After("one .and word\nnext", Keys);
            assert_eq!(Found, Cursor, "{Keys}");
        }
    }
    #[test]
    fn OperatorsTakeMotionsCountsAndLines() {
        for (Text, Keys, Expected) in [
            ("one two three", "Dw", "two three"),
            ("one two three", "D2w", "Three"),
            ("one two", "cwnew\x1b", "new two"),
            ("one two", "Wdiw", "one "),
            ("one two", "WD", "one "),
            ("one two", "Dfw", "O"),
            ("One", "Xp", "Noe"),
            ("One", "Ra", "Ane"),
            ("one\ntwo\nthree", "Dd", "two\nthree"),
            ("one\ntwo\nthree", "Dj", "Three"),
            ("one\ntwo", "Jdd", "One"),
            ("one\ntwo", "Yyp", "one\none\ntwo"),
            ("one\ntwo", "Jyyp", "one\ntwo\ntwo"),
            ("one\ntwo", "Ddp", "two\none"),
            ("one\ntwo", "ccnew\x1b", "new\ntwo"),
            ("One", "onew\x1b", "one\nnew"),
            ("One", "Onew\x1b", "new\none"),
            ("One", "A!\x1b", "one!"),
            ("One", "Xxu", "Ne"),
            ("one two", "Dzw", "one two"),
            ("\u{4e2d}\u{6587} x", "X", "\u{6587} x"),
            ("", "Xddwbe", ""),
        ] {
            assert_eq!(After(Text, Keys).0, Expected, "{Text:?} {Keys:?}");
        }
    }
}
