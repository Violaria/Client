use super::{
    controller::App,
    editor::{position, rows, visible},
    view::{panel, safe},
};
use crate::messages::Message as M;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

fn color(color: vt100::Color) -> Color {
    match color {
        vt100::Color::Default => Color::Reset,
        vt100::Color::Idx(index) => Color::Indexed(index),
        vt100::Color::Rgb(red, green, blue) => Color::Rgb(red, green, blue),
    }
}
fn style(cell: &vt100::Cell) -> Style {
    let mut style = Style::default()
        .fg(color(cell.fgcolor()))
        .bg(color(cell.bgcolor()));
    for (active, modifier) in [
        (cell.bold(), Modifier::BOLD),
        (cell.dim(), Modifier::DIM),
        (cell.italic(), Modifier::ITALIC),
        (cell.underline(), Modifier::UNDERLINED),
        (cell.inverse(), Modifier::REVERSED),
    ] {
        if active {
            style = style.add_modifier(modifier);
        }
    }
    style
}
pub(super) fn draw(frame: &mut Frame, app: &mut App, area: Rect) {
    let Some(terminal) = &mut app.terminalJob else {
        return;
    };
    let locale = &app.locale;
    let block = panel(format!(
        "{} · {}",
        locale.t(M::TerminalPanel),
        safe(&terminal.job)
    ));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let regions = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(1),
        Constraint::Length(4),
        Constraint::Length(4),
    ])
    .split(inner);
    let state = match &terminal.view {
        None => locale.t(M::Loading),
        Some(view) => locale.state(match view.state {
            armillaryProtocol::PtyState::Running => "running",
            armillaryProtocol::PtyState::Exited => "exited",
            armillaryProtocol::PtyState::Cancelled => "cancelled",
            armillaryProtocol::PtyState::TimedOut => "timedOut",
            armillaryProtocol::PtyState::Failed => "failed",
        }),
    };
    let reported = terminal
        .view
        .as_ref()
        .and_then(|view| view.externalStatus.as_ref())
        .map_or_else(String::new, |report| {
            use armillaryProtocol::ExternalTerminalState::*;
            let state = locale.state(match report.state {
                Idle => "idle",
                Working => "working",
                Done => "completed",
                Blocked => "blocked",
                Error => "failed",
            });
            format!(" · {} · {state}", locale.t(M::TerminalReported))
        });
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(format!(
                "{state}{reported} · {}",
                if terminal.busy || terminal.waitingForObservation() {
                    locale.t(M::TuiBusy)
                } else if terminal.pending {
                    locale.t(M::TerminalPending)
                } else {
                    String::new()
                }
            )),
            Line::from(if terminal.incomplete {
                locale.t(M::TerminalIncomplete)
            } else {
                locale.t(M::TerminalHint)
            }),
            Line::from(safe(&terminal.fault)),
        ]),
        regions[0],
    );
    terminal.viewport = regions[1];
    let mut lines = Vec::new();
    for row in 0..regions[1].height.min(terminal.screen.size().0) {
        let mut spans = Vec::new();
        for column in 0..regions[1].width.min(terminal.screen.size().1) {
            if let Some(cell) = terminal.screen.cell(row, column) {
                if cell.is_wide_continuation() || (cell.is_wide() && column + 1 >= regions[1].width)
                {
                    continue;
                }
                let contents = cell.contents();
                spans.push(Span::styled(
                    if contents.is_empty() {
                        " ".to_string()
                    } else {
                        safe(contents)
                    },
                    style(cell),
                ));
            }
        }
        lines.push(Line::from(spans));
    }
    frame.render_widget(Paragraph::new(lines), regions[1]);
    let block = panel(format!(
        "{} · {} / {} {}",
        locale.t(M::TerminalDraft),
        terminal.editor.buffer.text.len(),
        armillaryProtocol::LIMIT_PTY_INPUT_BYTES,
        locale.t(M::TerminalBytes)
    ));
    let input = block.inner(regions[2]);
    frame.render_widget(block, regions[2]);
    let text = &terminal.editor.buffer.text;
    let lines = rows(text, input.width as usize);
    let (row, column) = position(text, &lines, terminal.editor.buffer.cursor);
    let start = row.saturating_sub(input.height.saturating_sub(1) as usize);
    let lines: Vec<Line<'static>> = lines
        .iter()
        .skip(start)
        .take(input.height as usize)
        .map(|range| Line::from(visible(&text[range.clone()])))
        .collect();
    frame.render_widget(Paragraph::new(lines), input);
    if input.width > 0 && input.height > 0 {
        frame.set_cursor_position((
            input.x + (column as u16).min(input.width - 1),
            input.y + (row - start) as u16,
        ));
    }
    frame.render_widget(
        Paragraph::new(format!(
            "{} · {}",
            app.keys.hint(
                locale,
                &[super::keys::Action::Send, super::keys::Action::Newline]
            ),
            locale.t(M::TerminalKeys)
        ))
        .wrap(ratatui::widgets::Wrap { trim: false }),
        regions[3],
    );
}
