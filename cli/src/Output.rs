//! The only path from this process to the terminal. Model output, tool
//! results and server text all pass through `Printable`, so none of them can
//! carry an escape sequence to the user's terminal.
use crate::Present::{AccentColour, AccentEntry, Depth, Role, Row, Text};
use std::{
    fmt::Display,
    io::{IsTerminal, Write, stderr, stdout},
};

/// Removes control characters other than line feed and tab.
pub fn Printable(Text: &str) -> String {
    Text.chars()
        .filter(|Character| !Character.is_control() || matches!(Character, '\n' | '\t'))
        .collect()
}
/// Writes filtered text and an optional line end. A terminal that no longer
/// accepts output ends the command, as the standard print macros do.
fn Write(mut Target: impl Write, Text: impl Display, LineEnd: &str) {
    write!(Target, "{}{LineEnd}", Printable(&Text.to_string())).expect("Terminal output");
}
/// Writes one line to standard output.
pub fn Line(Text: impl Display) {
    Write(stdout().lock(), Text, "\n");
}
/// Writes text to standard output without ending the line.
pub fn Text(Text: impl Display) {
    Write(stdout().lock(), Text, "");
}
/// Writes one line to standard error.
pub fn Notice(Text: impl Display) {
    Write(stderr().lock(), Text, "\n");
}
/// Writes text to standard error without ending the line.
pub fn Prompt(Text: impl Display) {
    Write(stderr().lock(), Text, "");
}
/// Whether style may be written to a stream: it is a terminal and the
/// environment does not ask for plain output.
fn Styled(Terminal: bool) -> bool {
    Terminal && std::env::var_os("NO_COLOR").is_none_or(|Value| Value.is_empty())
}
/// The select-graphic-rendition parameters of a role; none for plain text.
fn Rendition(Role: Role, Depth: Depth) -> String {
    match (Role, Depth) {
        (Role::Markup { Modifiers, Accent }, _) => {
            use ratatui::style::Modifier;
            let mut Codes = Vec::new();
            for (Attribute, Code) in [
                (Modifier::BOLD, "1"),
                (Modifier::ITALIC, "3"),
                (Modifier::UNDERLINED, "4"),
                (Modifier::CROSSED_OUT, "9"),
            ] {
                if Modifiers.contains(Attribute) {
                    Codes.push(Code.to_string());
                }
            }
            if Accent {
                Codes.push(Rendition(Role::Accent, Depth));
            }
            Codes.join(";")
        }
        (Role::Plain, _) => String::new(),
        (Role::Strong, _) => "1".into(),
        (Role::Dim, _) => "2".into(),
        (Role::Accent, Depth::Full) => format!(
            "38;2;{};{};{}",
            AccentColour[0], AccentColour[1], AccentColour[2]
        ),
        (Role::Accent, Depth::Indexed) => format!("38;5;{AccentEntry}"),
        (Role::Good, _) => "32".into(),
        (Role::Warn, _) => "33".into(),
        (Role::Run, _) => "34".into(),
        (Role::Bad, _) => "31".into(),
        (Role::Colour([R, G, B]), Depth::Full) => format!("38;2;{R};{G};{B}"),
        (Role::Colour(Rgb), Depth::Indexed) => format!("38;5;{}", crate::Present::CubeEntry(Rgb)),
    }
}
/// One row as terminal text. Span text is filtered; style comes from the
/// role alone and only when `style` is set.
fn Render(Row: &Row, Style: bool) -> String {
    let mut Line = String::new();
    for Span in Row {
        let Text = Printable(&Span.Text);
        let Rendition = Rendition(Span.Role, Depth::Current());
        if Style && !Rendition.is_empty() && !Text.is_empty() {
            Line.push_str(&format!("\u{1b}[{Rendition}m{Text}\u{1b}[0m"));
        } else {
            Line.push_str(&Text);
        }
    }
    Line
}
/// Writes all rows in one piece, so that a reader that stops early sees
/// whole text or none.
fn WriteRows(mut Target: impl Write, Text: &Text, Style: bool) {
    let mut Lines = String::new();
    for Row in &Text.Rows {
        Lines.push_str(&Render(Row, Style));
        Lines.push('\n');
    }
    Target.write_all(Lines.as_bytes()).expect("Terminal output");
}
/// Writes rows to standard output, styled when it is a terminal.
pub fn Show(Text: &Text) {
    let Target = stdout();
    let Style = Styled(Target.is_terminal());
    WriteRows(Target.lock(), Text, Style);
}
/// Writes rows to standard error, styled when it is a terminal.
pub fn ShowNotice(Text: &Text) {
    let Target = stderr();
    let Style = Styled(Target.is_terminal());
    WriteRows(Target.lock(), Text, Style);
}
/// Writes a picture of coloured cells to standard output: in the colours of
/// the terminal's depth when it is a terminal, else its characters alone.
/// `entry` gives the entry of the 256-colour palette a colour takes.
pub fn Picture(Rows: &[Vec<crate::Canvas::Cell>], Entry: fn(crate::Canvas::Colour) -> u8) {
    let Target = stdout();
    let Style = Styled(Target.is_terminal());
    let Colour = |Layer: u8, Colour: crate::Canvas::Colour| match Depth::Current() {
        Depth::Full => format!("{Layer};2;{};{};{}", Colour[0], Colour[1], Colour[2]),
        Depth::Indexed => format!("{Layer};5;{}", Entry(Colour)),
    };
    let mut Lines = String::new();
    for Row in Rows {
        for Cell in Row {
            if Style {
                let (Fore, Ground) = (Colour(38, Cell.Fore), Colour(48, Cell.Ground));
                Lines.push_str(&format!("\u{1b}[{Fore};{Ground}m{}", Cell.Glyph));
            } else {
                Lines.push(Cell.Glyph);
            }
        }
        if Style {
            Lines.push_str("\u{1b}[0m");
        }
        Lines.push('\n');
    }
    Target
        .lock()
        .write_all(Lines.as_bytes())
        .expect("Terminal output");
}
/// Writes secondary text on the error stream: dim on a terminal.
pub fn Aside(Text: impl Display) {
    let mut Shown = Text::default();
    for Line in Text.to_string().split('\n') {
        Shown.Row(vec![crate::Present::Dim(Line)]);
    }
    ShowNotice(&Shown);
}
/// The display columns of standard output when it is a terminal.
pub fn Columns() -> Option<usize> {
    if !stdout().is_terminal() {
        return None;
    }
    crossterm::terminal::size()
        .ok()
        .map(|(Columns, _)| Columns as usize)
}

#[cfg(test)]
mod Tests {
    use super::*;
    use crate::Present::{Plain, Span};
    #[test]
    fn RowsAreStyledByRoleOnlyAndPlainWithoutStyle() {
        let Row = vec![Span("ok\u{1b}[2J", Role::Good), Plain(" name")];
        assert_eq!(Render(&Row, true), "\u{1b}[32mok[2J\u{1b}[0m name");
        assert_eq!(Render(&Row, false), "ok[2J name");
        assert!(!Styled(false));
    }
    #[test]
    fn TheAccentIsWrittenInTheDepthOfTheTerminal() {
        assert_eq!(Rendition(Role::Accent, Depth::Full), "38;2;210;179;119");
        assert_eq!(Rendition(Role::Accent, Depth::Indexed), "38;5;179");
        let Of = |Term: &str, Colorterm: &str| {
            Depth::Of(|Name| {
                let Value = match Name {
                    "TERM" => Term,
                    "COLORTERM" => Colorterm,
                    _ => "",
                };
                (!Value.is_empty()).then(|| Value.to_owned())
            })
        };
        assert_eq!(Of("xterm-256color", ""), Depth::Full);
        assert_eq!(Of("tmux-256color", "truecolor"), Depth::Full);
        assert_eq!(Of("tmux-256color", ""), Depth::Indexed);
        assert_eq!(Of("linux", ""), Depth::Indexed);
    }
    #[test]
    fn EscapeSequencesLoseTheirControlCharacters() {
        assert_eq!(
            Printable("a\u{1b}[2J\u{1b}]0;title\u{7}b\r\n\tc\u{9b}31m\u{0}"),
            "a[2J]0;titleb\n\tc31m"
        );
    }
}
