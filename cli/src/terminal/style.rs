//! Maps presentation roles to ratatui styles in the active workbench palette.
use super::editor::visible;
use super::theme::Palette;
use crate::present::{Role, Span, Text};
use ratatui::{
    style::{Modifier, Style},
    text::Line,
};
use std::cell::Cell;

thread_local! {
    static PALETTE: Cell<Palette> = const { Cell::new(Palette::TERMINAL) };
}
/// All widgets in one synchronous frame see its window's preview or saved palette.
pub(super) fn withPalette(palette: Palette, draw: impl FnOnce()) {
    let previous = PALETTE.replace(palette);
    draw();
    PALETTE.set(previous);
}
pub(super) fn style(role: Role) -> Style {
    let palette = PALETTE.get();
    let plain = Style::default().fg(palette.text).bg(palette.background);
    match role {
        Role::Markup { modifiers, accent } => {
            let base = if accent {
                plain.fg(palette.accent)
            } else {
                plain
            };
            base.add_modifier(modifiers)
        }
        Role::Plain => plain,
        Role::Strong => plain.add_modifier(Modifier::BOLD),
        Role::Dim => plain.add_modifier(Modifier::DIM),
        Role::Accent => plain.fg(palette.accent),
        Role::Good => plain.fg(palette.good),
        Role::Warn => plain.fg(palette.warn),
        Role::Bad => plain.fg(palette.bad),
    }
}
/// A row as a styled line; control characters that reached it are replaced.
pub(super) fn line(row: &[Span]) -> Line<'static> {
    Line::from(
        row.iter()
            .map(|span| ratatui::text::Span::styled(visible(&span.text), style(span.role)))
            .collect::<Vec<_>>(),
    )
}
/// Paint through the right edge, including explicit empty and wrapped input lines.
pub(super) fn userLine(row: &[Span], width: usize) -> Line<'static> {
    let palette = PALETTE.get();
    let mut result = line(row);
    let padding = width.saturating_sub(result.width());
    if padding > 0 {
        result
            .spans
            .push(ratatui::text::Span::raw(" ".repeat(padding)));
    }
    for span in &mut result.spans {
        if span.style.fg.is_none() || span.style.fg == Some(palette.text) {
            span.style = span.style.fg(palette.userText);
        }
        span.style = span.style.bg(palette.userBackground);
    }
    result
}
/// A span of text from a model, a tool or the Host: control characters are
/// replaced, not removed, so that the reader sees that something was there.
pub(super) fn shown(text: impl AsRef<str>, role: Role) -> Span {
    Span {
        text: visible(text.as_ref()),
        role,
    }
}
/// One row per line of `text`, all in `role`.
pub(super) fn paragraph(target: &mut Text, text: &str, role: Role) {
    for line in text.split('\n') {
        target.row(vec![shown(line.trim_end_matches('\r'), role)]);
    }
}
