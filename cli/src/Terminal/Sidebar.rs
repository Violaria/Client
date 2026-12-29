//! Draws the sidebar on the left of the workbench: the Host's workspaces under
//! their devices, then the Sessions worth a row, each marked with its state as
//! the web console marks it. Collapsed, it is a strip of marks.
use super::{Controller::App, Style::Style, View::Safe};
use crate::{
    Messages::Message as M,
    Present::{self, Role},
    Workbench::{
        Model::SidebarLayout,
        Sidebar::{SessionRow, SpaceRow, State},
    },
};
use ratatui::{
    Frame,
    layout::Rect,
    style::Modifier,
    text::{Line, Span},
    widgets::Paragraph,
};

/// The width of the expanded sidebar until the person drags its edge.
pub(super) const WidthUsual: u16 = 28;
/// The width a drag of the edge keeps the expanded sidebar within.
pub(super) const WidthLeast: u16 = 20;
pub(super) const WidthMost: u16 = 60;
/// The width of the collapsed sidebar: a mark and the edge.
const Strip: u16 = 3;
/// Without a choice, the sidebar is expanded from this width of the terminal…
const ExpandFrom: u16 = 100;
/// …collapsed from this one, and hidden below it.
const StripFrom: u16 = 60;
/// Below this width the sidebar is hidden whatever was chosen.
const Least: u16 = 40;

/// Whether the sidebar is expanded in a terminal this wide.
pub(super) fn Expanded(Layout: SidebarLayout, Wide: u16) -> bool {
    match Layout.Expanded {
        Some(Chosen) => Chosen,
        None => Wide >= ExpandFrom,
    }
}
/// The columns the sidebar takes in a terminal this wide.
pub(super) fn Columns(Layout: SidebarLayout, Wide: u16) -> u16 {
    if Wide < Least {
        return 0;
    }
    if Expanded(Layout, Wide) {
        let Chosen = match Layout.Width {
            Some(Chosen) => Chosen,
            None => WidthUsual,
        };
        return Chosen.clamp(WidthLeast, WidthMost).min(Wide / 2);
    }
    if Layout.Expanded.is_none() && Wide < StripFrom {
        return 0;
    }
    Strip
}
/// The mark of a state, in the colours of the web console's Session marks:
/// waiting for the person in the accent, failed in red, finished in green,
/// working in the colour of work under way. An idle Session has none.
pub(super) fn MarkSpan(State: State) -> Option<Present::Span> {
    let Role = match State {
        State::Waiting => Role::Accent,
        State::Failed => Role::Bad,
        State::Done => Role::Good,
        State::Working => Role::Run,
        State::Idle => return None,
    };
    Some(Present::Span("●", Role))
}
/// The code a state is named by in the catalog of states.
pub(super) fn StateCode(State: State) -> &'static str {
    match State {
        State::Waiting => "Waiting",
        State::Failed => "Failed",
        State::Done => "Completed",
        State::Working => "Working",
        State::Idle => "Idle",
    }
}
/// The mark of a state in one column, blank when idle.
pub(super) fn Mark(State: State) -> Span<'static> {
    match MarkSpan(State) {
        Some(Mark) => Span::styled(Mark.Text, Style(Mark.Role)),
        None => Span::raw(" "),
    }
}

/// One row of the sidebar: its lines, and the index the mouse and the
/// selection know it by; a heading has none.
struct Entry {
    Lines: Vec<Line<'static>>,
    Index: Option<usize>,
}

pub(super) fn Draw(Frame: &mut Frame, App: &mut App, Area: Rect) {
    App.SidebarArea = Some(Area);
    App.SidebarHits.clear();
    if Area.width == 0 || Area.height == 0 {
        return;
    }
    let Edge = Rect {
        x: Area.right() - 1,
        width: 1,
        ..Area
    };
    Frame.render_widget(
        Paragraph::new(
            (0..Edge.height)
                .map(|_| Line::from(Span::styled("│", Style(Role::Dim))))
                .collect::<Vec<_>>(),
        ),
        Edge,
    );
    let Content = Rect {
        width: Area.width - 1,
        ..Area
    };
    let (Spaces, Sessions) = App.SidebarRows();
    let Selected = App.Sidebar;
    let Compact = Area.width <= Strip;
    let Width = Content.width as usize;
    // Each device heads its workspaces, the server first.
    let mut SpaceEntries: Vec<Entry> = Vec::new();
    for (Index, Row) in Spaces.iter().enumerate() {
        let Device = Row.Place.Device.as_ref();
        if !Compact && (Index == 0 || Spaces[Index - 1].Place.Device.as_ref() != Device) {
            let Online = Spaces
                .iter()
                .filter(|Other| Other.Place.Device.as_ref() == Device)
                .any(|Other| Other.Place.Online);
            let Name = match Device {
                Some(Device) => Device.clone(),
                None => App.Locale.T(M::HostWorkspace),
            };
            SpaceEntries.push(Entry {
                Lines: vec![DeviceLine(&Name, Online, Width)],
                Index: None,
            });
        }
        SpaceEntries.push(Entry {
            Lines: vec![SpaceLine(Row, Compact, Selected == Some(Index), Width)],
            Index: Some(Index),
        });
    }
    let SessionEntries: Vec<Entry> = Sessions
        .iter()
        .enumerate()
        .map(|(Offset, Row)| {
            let Index = Spaces.len() + Offset;
            Entry {
                Lines: vec![SessionLine(
                    App,
                    Row,
                    Compact,
                    Selected == Some(Index),
                    Width,
                )],
                Index: Some(Index),
            }
        })
        .collect();
    let Rule = Line::from(Span::styled(
        "─".repeat(Content.width as usize),
        Style(Role::Dim),
    ));
    let Heading = |Text: String| {
        Line::from(Span::styled(
            format!(" {}", Safe(Text)),
            Style(Role::Dim).add_modifier(Modifier::BOLD),
        ))
    };
    // The workspaces take the rows they need up to half the height.
    let Heads = u16::from(!Compact);
    let SpaceNeed = SpaceEntries
        .iter()
        .map(|Entry| Entry.Lines.len() as u16)
        .sum::<u16>();
    let SpaceHeight = SpaceNeed
        .min((Content.height / 2).max(Heads + 2))
        .min(Content.height);
    let Top = Rect {
        height: SpaceHeight,
        ..Content
    };
    let Rest = Rect {
        y: Content.y + SpaceHeight,
        height: Content.height - SpaceHeight,
        ..Content
    };
    Section(Frame, App, Top, None, SpaceEntries, Selected);
    if Rest.height == 0 {
        return;
    }
    Frame.render_widget(Paragraph::new(Rule.clone()), Rect { height: 1, ..Rest });
    let mut Below = Rect {
        y: Rest.y + 1,
        height: Rest.height - 1,
        ..Rest
    };
    // The approval the selected Session waits on stands under its rows.
    let Card = match App.SidebarApproval() {
        Some(Approval) if !Compact => ApprovalCard(App, Approval, Width),
        _ => Vec::new(),
    };
    let CardHeight = (Card.len() as u16 + 1).min(Below.height / 2);
    if !Card.is_empty() && CardHeight > 1 {
        Below.height -= CardHeight;
        let Place = Rect {
            y: Below.bottom(),
            height: CardHeight,
            ..Below
        };
        let mut Lines = vec![Rule];
        Lines.extend(Card);
        Frame.render_widget(Paragraph::new(Lines), Place);
    }
    Section(
        Frame,
        App,
        Below,
        (!Compact).then(|| Heading(App.Locale.T(M::Sessions))),
        SessionEntries,
        Selected,
    );
}
/// The approval a Session waits on as the sidebar shows it: the tool, its
/// arguments, the judgment, and the keys that answer it here.
fn ApprovalCard(App: &App, Approval: &serde_json::Value, Width: usize) -> Vec<Line<'static>> {
    let Locale = &App.Locale;
    let Wrapped = |Text: &str, Role: Role, Most: usize| -> Vec<Line<'static>> {
        Present::Text::Lines(&Safe(Text))
            .Reflow(Width.saturating_sub(1).max(1))
            .into_iter()
            .take(Most)
            .map(|Row| {
                let mut Spans = vec![Span::raw(" ")];
                Spans.extend(
                    Row.into_iter()
                        .map(|Part| Span::styled(Part.Text, Style(Role))),
                );
                Line::from(Spans)
            })
            .collect()
    };
    let Answers = super::Controller::NeedsAnswers(Approval);
    let Tool = crate::Wire::OptionalText(&Approval["Call"], "Name");
    let mut Lines = Wrapped(
        &format!(
            "◐ {} · {Tool}",
            Locale.T(M::AttentionKind { Kind: "Approval" })
        ),
        Role::Accent,
        1,
    );
    let Arguments =
        serde_json::to_string(&Approval["Call"]["Arguments"]).expect("JSON values serialize");
    Lines.extend(Wrapped(&Arguments, Role::Plain, 4));
    if let Some(Judgment) = Approval["Judgment"].as_str() {
        Lines.extend(Wrapped(Judgment, Role::Strong, 2));
    }
    // The keys break between items, not inside one.
    let Keys = Locale.T(if Answers {
        M::SidebarAnswerKeys
    } else {
        M::SidebarApprovalKeys
    });
    let mut Line = String::new();
    for Item in Keys.split(" · ") {
        let Joined = if Line.is_empty() {
            Item.to_owned()
        } else {
            format!("{Line} · {Item}")
        };
        if !Line.is_empty() && Present::Width(&[Present::Plain(&Joined)]) + 1 > Width {
            Lines.extend(Wrapped(&Line, Role::Dim, 1));
            Line = Item.to_owned();
        } else {
            Line = Joined;
        }
    }
    Lines.extend(Wrapped(&Line, Role::Dim, 1));
    Lines
}
/// Draws a section under its heading, scrolled so the selection stays in
/// sight, and keeps where each row went for the mouse.
fn Section(
    Frame: &mut Frame,
    App: &mut App,
    Area: Rect,
    Heading: Option<Line<'static>>,
    Entries: Vec<Entry>,
    Selected: Option<usize>,
) {
    let mut Lines: Vec<Line<'static>> = Heading.into_iter().collect();
    let Room = (Area.height as usize).saturating_sub(Lines.len());
    // Skip whole rows from the top until the selected one ends in sight.
    let mut Skip = 0;
    if let Some(Position) = Entries
        .iter()
        .position(|Entry| Entry.Index.is_some() && Entry.Index == Selected)
    {
        let Through: usize = Entries[..=Position]
            .iter()
            .map(|Entry| Entry.Lines.len())
            .sum();
        let mut Hidden = 0;
        while Through - Hidden > Room && Skip < Position {
            Hidden += Entries[Skip].Lines.len();
            Skip += 1;
        }
    }
    for Entry in Entries.into_iter().skip(Skip) {
        let Height = Entry.Lines.len();
        if Lines.len() + Height > Area.height as usize {
            break;
        }
        if let Some(Index) = Entry.Index {
            App.SidebarHits.push((
                Rect {
                    y: Area.y + Lines.len() as u16,
                    height: Height as u16,
                    ..Area
                },
                Index,
            ));
        }
        Lines.extend(Entry.Lines);
    }
    Frame.render_widget(Paragraph::new(Lines), Area);
}
/// A device as it heads its workspaces: bold while it is online.
fn DeviceLine(Name: &str, Online: bool, Width: usize) -> Line<'static> {
    let mut Spans = vec![Span::raw(" ")];
    Spans.extend(Fit(Name, Role::Dim, Width.saturating_sub(1)));
    let Line = Line::from(Spans);
    if Online {
        Line.patch_style(ratatui::style::Style::default().add_modifier(Modifier::BOLD))
    } else {
        Line
    }
}
/// Spans of a text cut to a width.
fn Fit(Text: &str, Role: Role, Room: usize) -> Vec<Span<'static>> {
    Present::Cut(&[Present::Span(Safe(Text), Role)], Room)
        .into_iter()
        .map(|Part| Span::styled(Part.Text, Style(Part.Role)))
        .collect()
}
/// A row: a bar when it is current, its mark, its name and, at its end, what
/// follows the name when there is room. Collapsed, the bar and the mark, the
/// mark a dot when idle. A selected row is reversed across the sidebar.
fn RowLine(
    State: State,
    (Name, NameRole): (&str, Role),
    End: Option<String>,
    Current: bool,
    Compact: bool,
    Selected: bool,
    Width: usize,
) -> Line<'static> {
    let Bar = if Current {
        Span::styled("▎", Style(Role::Accent))
    } else {
        Span::raw(" ")
    };
    let Reversed = |mut Line: Line<'static>| {
        if !Selected {
            return Line;
        }
        let Gap = Width.saturating_sub(Line.width());
        Line.spans.push(Span::raw(" ".repeat(Gap)));
        Line.patch_style(ratatui::style::Style::default().add_modifier(Modifier::REVERSED))
    };
    if Compact {
        let Shown = match State {
            State::Idle => Span::styled("·", Style(Role::Dim)),
            _ => Mark(State),
        };
        return Reversed(Line::from(vec![Bar, Shown]));
    }
    // The bar, a space, the mark and a space lead the name.
    let Room = Width.saturating_sub(4);
    // The end shows only while the name keeps eight columns.
    let End = End
        .map(Safe)
        .filter(|End| Room >= Line::from(End.as_str()).width() + 9);
    let EndWidth = End
        .as_ref()
        .map_or(0, |End| Line::from(End.as_str()).width() + 1);
    let mut Spans = vec![Bar, Span::raw(" "), Mark(State), Span::raw(" ")];
    Spans.extend(Fit(Name, NameRole, Room - EndWidth));
    if let Some(End) = End {
        let Gap = Width.saturating_sub(Line::from(Spans.clone()).width() + EndWidth - 1);
        Spans.push(Span::raw(" ".repeat(Gap)));
        Spans.push(Span::styled(End, Style(Role::Dim)));
    }
    Reversed(Line::from(Spans))
}
/// A workspace: its name, strong when the selected space belongs to it and
/// dimmed while its device is offline.
fn SpaceLine(Row: &SpaceRow, Compact: bool, Selected: bool, Width: usize) -> Line<'static> {
    let Role = match (Row.Active, Row.Place.Online) {
        (_, false) => Role::Dim,
        (true, true) => Role::Strong,
        (false, true) => Role::Plain,
    };
    RowLine(
        Row.State,
        (&Row.Place.Name, Role),
        None,
        Row.Active,
        Compact,
        Selected,
        Width,
    )
}
/// A Session: its title in its Recipe's colour, and how long ago it last
/// asked for the person or was created.
fn SessionLine(
    App: &App,
    Row: &SessionRow,
    Compact: bool,
    Selected: bool,
    Width: usize,
) -> Line<'static> {
    // Until its title is known, a Session is named by its short ID.
    let Title = match App.Titles.get(&Row.Session) {
        Some(Title) => Title.clone(),
        None => Present::ShortId(&Row.Session).to_owned(),
    };
    let Role = match App.RecipeColour(Row.Recipe.as_deref()) {
        Some(Colour) => Role::Colour(Colour),
        None if Row.Focused => Role::Strong,
        None => Role::Plain,
    };
    let Age = Row
        .Since
        .as_deref()
        .and_then(|Since| super::Panes::Age(Since, &App.Locale));
    RowLine(
        Row.State,
        (&Title, Role),
        Age,
        Row.Focused,
        Compact,
        Selected,
        Width,
    )
}
