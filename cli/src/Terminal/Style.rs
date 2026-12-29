//! Maps presentation roles to ratatui styles in the active workbench palette.
use super::Editor::Visible;
use super::Theme::Palette;
use crate::Present::{Role, Span, Text};
use ratatui::{
    style::{Modifier, Style},
    text::Line,
};
use std::cell::Cell;

thread_local! {
    static CurrentPalette: Cell<Palette> = const { Cell::new(Palette::Terminal) };
}
/// All widgets in one synchronous frame see its window's preview or saved palette.
pub(super) fn WithPalette(Palette: Palette, Draw: impl FnOnce()) {
    let Previous = CurrentPalette.replace(Palette);
    Draw();
    CurrentPalette.set(Previous);
}
/// The background of the palette in true colour; a dark ground when the
/// terminal decides it.
pub(super) fn Ground() -> [u8; 3] {
    match CurrentPalette.get().Background {
        ratatui::style::Color::Rgb(R, G, B) => [R, G, B],
        _ => [24, 24, 28],
    }
}
pub(super) fn Style(Role: Role) -> Style {
    let Palette = CurrentPalette.get();
    let Plain = Style::default().fg(Palette.Text).bg(Palette.Background);
    match Role {
        Role::Markup { Modifiers, Accent } => {
            let Base = if Accent {
                Plain.fg(Palette.Accent)
            } else {
                Plain
            };
            Base.add_modifier(Modifiers)
        }
        Role::Plain => Plain,
        Role::Strong => Plain.add_modifier(Modifier::BOLD),
        Role::Dim => Plain.add_modifier(Modifier::DIM),
        Role::Accent => Plain.fg(Palette.Accent),
        Role::Good => Plain.fg(Palette.Good),
        Role::Warn => Plain.fg(Palette.Warn),
        Role::Bad => Plain.fg(Palette.Bad),
        Role::Run => Plain.fg(Palette.Run),
        Role::Colour(Rgb) => Plain.fg(match crate::Present::Depth::Current() {
            crate::Present::Depth::Full => ratatui::style::Color::Rgb(Rgb[0], Rgb[1], Rgb[2]),
            crate::Present::Depth::Indexed => {
                ratatui::style::Color::Indexed(crate::Present::CubeEntry(Rgb))
            }
        }),
    }
}
/// A row as a styled line; control characters that reached it are replaced.
pub(super) fn Line(Row: &[Span]) -> Line<'static> {
    Line::from(
        Row.iter()
            .map(|Span| ratatui::text::Span::styled(Visible(&Span.Text), Style(Span.Role)))
            .collect::<Vec<_>>(),
    )
}
/// Paint through the right edge, including explicit empty and wrapped input lines.
pub(super) fn UserLine(Row: &[Span], Width: usize) -> Line<'static> {
    let Palette = CurrentPalette.get();
    let mut Result = Line(Row);
    let Padding = Width.saturating_sub(Result.width());
    if Padding > 0 {
        Result
            .spans
            .push(ratatui::text::Span::raw(" ".repeat(Padding)));
    }
    for Span in &mut Result.spans {
        if Span.style.fg.is_none() || Span.style.fg == Some(Palette.Text) {
            Span.style = Span.style.fg(Palette.UserText);
        }
        Span.style = Span.style.bg(Palette.UserBackground);
    }
    Result
}
/// A span of text from a model, a tool or the Host: control characters are
/// replaced, not removed, so that the reader sees that something was there.
pub(super) fn Shown(Text: impl AsRef<str>, Role: Role) -> Span {
    Span {
        Text: Visible(Text.as_ref()),
        Role,
    }
}
/// One row per line of `text`, all in `role`.
pub(super) fn Paragraph(Target: &mut Text, Text: &str, Role: Role) {
    for Line in Text.split('\n') {
        Target.Row(vec![Shown(Line.trim_end_matches('\r'), Role)]);
    }
}
