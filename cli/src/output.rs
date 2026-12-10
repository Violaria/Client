//! The only path from this process to the terminal. Model output, tool
//! results and server text all pass through `printable`, so none of them can
//! carry an escape sequence to the user's terminal.
use crate::present::{ACCENT, ACCENT_ENTRY, Depth, Role, Row, Text};
use std::{
    fmt::Display,
    io::{IsTerminal, Write, stderr, stdout},
};

/// Removes control characters other than line feed and tab.
pub fn printable(text: &str) -> String {
    text.chars()
        .filter(|character| !character.is_control() || matches!(character, '\n' | '\t'))
        .collect()
}
/// Writes filtered text and an optional line end. A terminal that no longer
/// accepts output ends the command, as the standard print macros do.
fn write(mut target: impl Write, text: impl Display, lineEnd: &str) {
    write!(target, "{}{lineEnd}", printable(&text.to_string())).expect("Terminal output");
}
/// Writes one line to standard output.
pub fn line(text: impl Display) {
    write(stdout().lock(), text, "\n");
}
/// Writes text to standard output without ending the line.
pub fn text(text: impl Display) {
    write(stdout().lock(), text, "");
}
/// Writes one line to standard error.
pub fn notice(text: impl Display) {
    write(stderr().lock(), text, "\n");
}
/// Writes text to standard error without ending the line.
pub fn prompt(text: impl Display) {
    write(stderr().lock(), text, "");
}
/// Whether style may be written to a stream: it is a terminal and the
/// environment does not ask for plain output.
fn styled(terminal: bool) -> bool {
    terminal && std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty())
}
/// The select-graphic-rendition parameters of a role; none for plain text.
fn rendition(role: Role, depth: Depth) -> String {
    match (role, depth) {
        (Role::Markup { modifiers, accent }, _) => {
            use ratatui::style::Modifier;
            let mut codes = Vec::new();
            for (attribute, code) in [
                (Modifier::BOLD, "1"),
                (Modifier::ITALIC, "3"),
                (Modifier::UNDERLINED, "4"),
                (Modifier::CROSSED_OUT, "9"),
            ] {
                if modifiers.contains(attribute) {
                    codes.push(code.to_string());
                }
            }
            if accent {
                codes.push(rendition(Role::Accent, depth));
            }
            codes.join(";")
        }
        (Role::Plain, _) => String::new(),
        (Role::Strong, _) => "1".into(),
        (Role::Dim, _) => "2".into(),
        (Role::Accent, Depth::Full) => format!("38;2;{};{};{}", ACCENT[0], ACCENT[1], ACCENT[2]),
        (Role::Accent, Depth::Indexed) => format!("38;5;{ACCENT_ENTRY}"),
        (Role::Good, _) => "32".into(),
        (Role::Warn, _) => "33".into(),
        (Role::Bad, _) => "31".into(),
    }
}
/// One row as terminal text. Span text is filtered; style comes from the
/// role alone and only when `style` is set.
fn render(row: &Row, style: bool) -> String {
    let mut line = String::new();
    for span in row {
        let text = printable(&span.text);
        let rendition = rendition(span.role, Depth::current());
        if style && !rendition.is_empty() && !text.is_empty() {
            line.push_str(&format!("\u{1b}[{rendition}m{text}\u{1b}[0m"));
        } else {
            line.push_str(&text);
        }
    }
    line
}
/// Writes all rows in one piece, so that a reader that stops early sees
/// whole text or none.
fn writeRows(mut target: impl Write, text: &Text, style: bool) {
    let mut lines = String::new();
    for row in &text.rows {
        lines.push_str(&render(row, style));
        lines.push('\n');
    }
    target.write_all(lines.as_bytes()).expect("Terminal output");
}
/// Writes rows to standard output, styled when it is a terminal.
pub fn show(text: &Text) {
    let target = stdout();
    let style = styled(target.is_terminal());
    writeRows(target.lock(), text, style);
}
/// Writes rows to standard error, styled when it is a terminal.
pub fn showNotice(text: &Text) {
    let target = stderr();
    let style = styled(target.is_terminal());
    writeRows(target.lock(), text, style);
}
/// Writes a picture of coloured cells to standard output: in the colours of
/// the terminal's depth when it is a terminal, else its characters alone.
/// `entry` gives the entry of the 256-colour palette a colour takes.
pub fn picture(rows: &[Vec<crate::canvas::Cell>], entry: fn(crate::canvas::Colour) -> u8) {
    let target = stdout();
    let style = styled(target.is_terminal());
    let colour = |layer: u8, colour: crate::canvas::Colour| match Depth::current() {
        Depth::Full => format!("{layer};2;{};{};{}", colour[0], colour[1], colour[2]),
        Depth::Indexed => format!("{layer};5;{}", entry(colour)),
    };
    let mut lines = String::new();
    for row in rows {
        for cell in row {
            if style {
                let (fore, ground) = (colour(38, cell.fore), colour(48, cell.ground));
                lines.push_str(&format!("\u{1b}[{fore};{ground}m{}", cell.glyph));
            } else {
                lines.push(cell.glyph);
            }
        }
        if style {
            lines.push_str("\u{1b}[0m");
        }
        lines.push('\n');
    }
    target
        .lock()
        .write_all(lines.as_bytes())
        .expect("Terminal output");
}
/// Writes secondary text on the error stream: dim on a terminal.
pub fn aside(text: impl Display) {
    let mut shown = Text::default();
    for line in text.to_string().split('\n') {
        shown.row(vec![crate::present::dim(line)]);
    }
    showNotice(&shown);
}
/// The display columns of standard output when it is a terminal.
pub fn columns() -> Option<usize> {
    if !stdout().is_terminal() {
        return None;
    }
    crossterm::terminal::size()
        .ok()
        .map(|(columns, _)| columns as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::present::{plain, span};
    #[test]
    fn rowsAreStyledByRoleOnlyAndPlainWithoutStyle() {
        let row = vec![span("ok\u{1b}[2J", Role::Good), plain(" name")];
        assert_eq!(render(&row, true), "\u{1b}[32mok[2J\u{1b}[0m name");
        assert_eq!(render(&row, false), "ok[2J name");
        assert!(!styled(false));
    }
    #[test]
    fn theAccentIsWrittenInTheDepthOfTheTerminal() {
        assert_eq!(rendition(Role::Accent, Depth::Full), "38;2;210;179;119");
        assert_eq!(rendition(Role::Accent, Depth::Indexed), "38;5;179");
        let of = |term: &str, colorterm: &str| {
            Depth::of(|name| {
                let value = match name {
                    "TERM" => term,
                    "COLORTERM" => colorterm,
                    _ => "",
                };
                (!value.is_empty()).then(|| value.to_owned())
            })
        };
        assert_eq!(of("xterm-256color", ""), Depth::Full);
        assert_eq!(of("tmux-256color", "truecolor"), Depth::Full);
        assert_eq!(of("tmux-256color", ""), Depth::Indexed);
        assert_eq!(of("linux", ""), Depth::Indexed);
    }
    #[test]
    fn escapeSequencesLoseTheirControlCharacters() {
        assert_eq!(
            printable("a\u{1b}[2J\u{1b}]0;title\u{7}b\r\n\tc\u{9b}31m\u{0}"),
            "a[2J]0;titleb\n\tc31m"
        );
    }
}
