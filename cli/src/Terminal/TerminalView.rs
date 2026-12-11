use super::{
    Controller::App,
    Editor::{Position, Rows, Visible},
    View::{Panel, Safe},
};
use crate::Messages::Message as M;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

fn Color(Color: vt100::Color) -> Color {
    match Color {
        vt100::Color::Default => Color::Reset,
        vt100::Color::Idx(Index) => Color::Indexed(Index),
        vt100::Color::Rgb(Red, Green, Blue) => Color::Rgb(Red, Green, Blue),
    }
}
fn Style(Cell: &vt100::Cell) -> Style {
    let mut Style = Style::default()
        .fg(Color(Cell.fgcolor()))
        .bg(Color(Cell.bgcolor()));
    for (Active, Modifier) in [
        (Cell.bold(), Modifier::BOLD),
        (Cell.dim(), Modifier::DIM),
        (Cell.italic(), Modifier::ITALIC),
        (Cell.underline(), Modifier::UNDERLINED),
        (Cell.inverse(), Modifier::REVERSED),
    ] {
        if Active {
            Style = Style.add_modifier(Modifier);
        }
    }
    Style
}
pub(super) fn Draw(Frame: &mut Frame, App: &mut App, Area: Rect) {
    let Some(Terminal) = &mut App.TerminalJob else {
        return;
    };
    let Locale = &App.Locale;
    let Block = Panel(format!(
        "{} · {}",
        Locale.T(M::TerminalPanel),
        Safe(&Terminal.Job)
    ));
    let Inner = Block.inner(Area);
    Frame.render_widget(Block, Area);
    let Regions = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(1),
        Constraint::Length(4),
        Constraint::Length(4),
    ])
    .split(Inner);
    let State = match &Terminal.View {
        None => Locale.T(M::Loading),
        Some(View) => Locale.State(match View.State {
            ArmillaryProtocol::PtyState::Running => "Running",
            ArmillaryProtocol::PtyState::Exited => "Exited",
            ArmillaryProtocol::PtyState::Cancelled => "Cancelled",
            ArmillaryProtocol::PtyState::TimedOut => "TimedOut",
            ArmillaryProtocol::PtyState::Failed => "Failed",
        }),
    };
    let Reported = Terminal
        .View
        .as_ref()
        .and_then(|View| View.ExternalStatus.as_ref())
        .map_or_else(String::new, |Report| {
            use ArmillaryProtocol::ExternalTerminalState::*;
            let State = Locale.State(match Report.State {
                Idle => "Idle",
                Working => "Working",
                Done => "Completed",
                Blocked => "Blocked",
                Error => "Failed",
            });
            format!(" · {} · {State}", Locale.T(M::TerminalReported))
        });
    Frame.render_widget(
        Paragraph::new(vec![
            Line::from(format!(
                "{State}{Reported} · {}",
                if Terminal.Busy || Terminal.WaitingForObservation() {
                    Locale.T(M::TuiBusy)
                } else if Terminal.Pending {
                    Locale.T(M::TerminalPending)
                } else {
                    String::new()
                }
            )),
            Line::from(if Terminal.Incomplete {
                Locale.T(M::TerminalIncomplete)
            } else {
                Locale.T(M::TerminalHint)
            }),
            Line::from(Safe(&Terminal.Fault)),
        ]),
        Regions[0],
    );
    Terminal.Viewport = Regions[1];
    let mut Lines = Vec::new();
    for Row in 0..Regions[1].height.min(Terminal.Screen.size().0) {
        let mut Spans = Vec::new();
        for Column in 0..Regions[1].width.min(Terminal.Screen.size().1) {
            if let Some(Cell) = Terminal.Screen.cell(Row, Column) {
                if Cell.is_wide_continuation() || (Cell.is_wide() && Column + 1 >= Regions[1].width)
                {
                    continue;
                }
                let Contents = Cell.contents();
                Spans.push(Span::styled(
                    if Contents.is_empty() {
                        " ".to_string()
                    } else {
                        Safe(Contents)
                    },
                    Style(Cell),
                ));
            }
        }
        Lines.push(Line::from(Spans));
    }
    Frame.render_widget(Paragraph::new(Lines), Regions[1]);
    let Block = Panel(format!(
        "{} · {} / {} {}",
        Locale.T(M::TerminalDraft),
        Terminal.Editor.Buffer.Text.len(),
        ArmillaryProtocol::LimitPtyInputBytes,
        Locale.T(M::TerminalBytes)
    ));
    let Input = Block.inner(Regions[2]);
    Frame.render_widget(Block, Regions[2]);
    let Text = &Terminal.Editor.Buffer.Text;
    let Lines = Rows(Text, Input.width as usize);
    let (Row, Column) = Position(Text, &Lines, Terminal.Editor.Buffer.Cursor);
    let Start = Row.saturating_sub(Input.height.saturating_sub(1) as usize);
    let Lines: Vec<Line<'static>> = Lines
        .iter()
        .skip(Start)
        .take(Input.height as usize)
        .map(|Range| Line::from(Visible(&Text[Range.clone()])))
        .collect();
    Frame.render_widget(Paragraph::new(Lines), Input);
    if Input.width > 0 && Input.height > 0 {
        Frame.set_cursor_position((
            Input.x + (Column as u16).min(Input.width - 1),
            Input.y + (Row - Start) as u16,
        ));
    }
    Frame.render_widget(
        Paragraph::new(format!(
            "{} · {}",
            App.Keys.Hint(
                Locale,
                &[super::Keys::Action::Send, super::Keys::Action::Newline]
            ),
            Locale.T(M::TerminalKeys)
        ))
        .wrap(ratatui::widgets::Wrap { trim: false }),
        Regions[3],
    );
}
