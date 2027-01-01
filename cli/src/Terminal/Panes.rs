//! Draws the workbench: the sidebar, the tab bar and the panes of the
//! selected tab.
use crate::Workbench::Split::Rect as BoundsRect;
pub(super) fn Bounds(Area: Rect) -> BoundsRect {
    BoundsRect::New(Area.x, Area.y, Area.width, Area.height)
}
pub(super) fn ScreenRect(Bounds: BoundsRect) -> Rect {
    Rect::new(Bounds.X, Bounds.Y, Bounds.Width, Bounds.Height)
}
use super::{
    Controller::App,
    Style::{Line, Shown, Style},
    View::{Frame as Bordered, Safe},
};
use crate::{
    Locale,
    Messages::Message as M,
    Present::{self, Role},
    Views::AttentionMark,
    Wire::OptionalText,
    Workbench::View,
};
use ArmillaryProtocol::{AttentionItem, AttentionKind};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use unicode_width::UnicodeWidthStr;

/// The width a notice takes in the tab bar.
const NoticeWidth: usize = 36;

fn KindName(Kind: &AttentionKind) -> &'static str {
    match Kind {
        AttentionKind::Approval => "Approval",
        AttentionKind::Decision => "Decision",
        AttentionKind::Reconcile => "Reconcile",
        AttentionKind::Interrupted => "Interrupted",
        AttentionKind::Failed => "Failed",
        AttentionKind::Completed => "Completed",
    }
}
/// The mark of an attention kind, as the command line's attention list shows it.
fn Mark(Kind: &AttentionKind) -> Span<'static> {
    let (Mark, Role) = AttentionMark(Kind);
    Span::styled(Mark, Style(Role))
}
/// One attention item in words: its kind, its Session and the reason.
pub(super) fn ItemText(Item: &AttentionItem, Locale: &Locale) -> String {
    let mut Parts = vec![Locale.T(M::AttentionKind {
        Kind: KindName(&Item.Kind),
    })];
    Parts.extend(Item.Subject.SessionId.clone());
    Parts.push(Item.Reason.clone());
    Safe(Parts.join(" · "))
}
/// How long ago something happened, in the largest whole unit.
pub(super) fn Age(Stamp: &str, Locale: &Locale) -> Option<String> {
    let At = time::OffsetDateTime::parse(Stamp, &time::format_description::well_known::Rfc3339);
    let Minutes = (time::OffsetDateTime::now_utc() - At.ok()?).whole_minutes();
    let Amount = |Count: i64| Count.to_string();
    Some(match Minutes {
        ..1 => Locale.T(M::AgoNow),
        1..60 => Locale.T(M::AgoMinutes {
            Amount: &Amount(Minutes),
        }),
        60..1440 => Locale.T(M::AgoHours {
            Amount: &Amount(Minutes / 60),
        }),
        _ => Locale.T(M::AgoDays {
            Amount: &Amount(Minutes / 1440),
        }),
    })
}
/// One attention item as the sidebar and the attention pane list it: what
/// its Session is about, how it stands unless it completed, and its age at
/// the end of the row when the row has a width.
pub(super) fn ItemLine(
    Item: &AttentionItem,
    App: &App,
    Selected: bool,
    Width: Option<usize>,
) -> Line<'static> {
    let mut About = match &Item.Subject.SessionId {
        Some(Session) => match App.Titles.get(Session) {
            Some(Title) => Safe(Title),
            None => {
                let mut Parts: Vec<String> = Vec::new();
                Parts.extend(Item.Recipe.as_ref().map(|Recipe| Recipe.Id.clone()));
                Parts.push(Present::ShortId(Session).to_owned());
                Safe(Parts.join(" · "))
            }
        },
        None => Safe(&Item.Reason),
    };
    if Item.Kind != AttentionKind::Completed {
        let Kind = App.Locale.T(M::AttentionKind {
            Kind: KindName(&Item.Kind),
        });
        About = format!("{Kind} · {About}");
    }
    let Age = Age(&Item.CreatedAt, &App.Locale).map_or_else(String::new, |Age| format!(" {Age}"));
    let About = format!(" {About}");
    // The mark is one column wide.
    let Room = Width.map_or(NoticeWidth, |Width| Width.saturating_sub(1 + Age.width()));
    let mut Text = String::new();
    for Span in Present::Cut(&[Present::Plain(&About)], Room) {
        Text.push_str(&Span.Text);
    }
    let Gap = Width.map_or(0, |_| Room.saturating_sub(Text.width()));
    let (Plain, Dimmed) = if Selected {
        let Reversed = Style::default().add_modifier(Modifier::REVERSED);
        (Reversed, Reversed)
    } else {
        (Style::default(), Style(Role::Dim))
    };
    Line::from(vec![
        Mark(&Item.Kind),
        Span::styled(format!("{Text}{}", " ".repeat(Gap)), Plain),
        Span::styled(Age, Dimmed),
    ])
}
fn ViewName(View: &View) -> &'static str {
    match View {
        View::Session { .. } => "Session",
        View::Run { .. } => "Run",
        View::AgentExecution { .. } => "AgentExecution",
        View::Job { .. } => "Job",
        View::Lobby => "Lobby",
        View::GatewayUsage => "GatewayUsage",
        View::Host => "Host",
    }
}
fn ViewTitle(App: &App, View: &View) -> String {
    let Kind = App.Locale.T(M::ViewKind {
        Kind: ViewName(View),
    });
    let Detail = match View {
        View::Session { Session } => Session.clone(),
        View::Run { Run, .. } => Run.clone(),
        View::AgentExecution {
            Agent, Execution, ..
        } => format!("{Agent} · {Execution}"),
        View::Job { Job, .. } => Job.clone(),
        View::Lobby | View::GatewayUsage | View::Host => return Kind,
    };
    let Stopped = match View.BoundSession() {
        Some(Session) if App.Stopped(Session) => {
            format!(" · {}", App.Locale.T(M::WorkbenchStopped))
        }
        _ => String::new(),
    };
    Safe(format!("{Kind} · {Detail}{Stopped}"))
}

pub(super) fn Draw(Frame: &mut Frame, App: &mut App, Area: Rect) {
    let Columns = super::Sidebar::Columns(App.Workbench.Sidebar, Area.width);
    let [Side, Main] =
        Layout::horizontal([Constraint::Length(Columns), Constraint::Min(1)]).areas(Area);
    if Columns > 0 {
        super::Sidebar::Draw(Frame, App, Side);
    } else {
        App.SidebarArea = None;
        App.SidebarHits.clear();
    }
    let [Bar, Panes] = Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(Main);
    TabBar(Frame, App, Bar);
    App.PaneArea = Panes;
    let Some(Tab) = App.Workbench.ActiveTab() else {
        // No tab is open: the sky clock has the pane area.
        super::SkyClock::Draw(Frame, App, Panes);
        return;
    };
    if Tab.Views.len() == 1 && Tab.Views.values().all(|View| *View == View::Lobby) {
        // The lobby alone in its tab has the pane area.
        Lobby(Frame, App, Panes, true);
        return;
    }
    let Shown: Vec<_> = Tab
        .Layout
        .Panes(Bounds(Panes))
        .into_iter()
        .filter_map(|Pane| {
            Some((
                ScreenRect(Pane.Rect),
                Pane.IsFocused,
                Tab.Views.get(&Pane.Id)?.clone(),
            ))
        })
        .collect();
    for (Rect, Focused, View) in Shown {
        Pane(Frame, App, Rect, Focused, &View);
    }
}
fn TabBar(Frame: &mut Frame, App: &App, Area: Rect) {
    let Workbench = &App.Workbench;
    let mut Spans = Vec::new();
    let (_, Sessions) = App.SidebarRows();
    let Active = Workbench.ActiveTab().map(|Tab| Tab.Id.clone());
    for (Index, Tab) in Workbench.ListedTabs().into_iter().enumerate() {
        let Style = if Active.as_deref() == Some(Tab.Id.as_str()) {
            Style::default().add_modifier(Modifier::REVERSED)
        } else {
            Style::default()
        };
        Spans.push(Span::styled(
            format!(" {}:{} ", Index + 1, Safe(&Tab.Name)),
            Style,
        ));
        // The tab takes the most urgent state of the Sessions it shows.
        if let Some(State) = Sessions
            .iter()
            .filter(|Row| Tab.Sessions().any(|Shown| Shown == Row.Session))
            .map(|Row| Row.State)
            .max()
            .filter(|State| *State != crate::Workbench::Sidebar::State::Idle)
        {
            Spans.push(super::Sidebar::Mark(State));
        }
    }
    let Settled = Workbench.Tabs().filter(|Tab| Tab.Settled.is_some()).count();
    if Settled > 0 {
        Spans.push(Span::styled(
            format!(
                "  {}",
                App.Locale.T(M::WorkbenchSettled {
                    Count: Settled as u64
                })
            ),
            Style(Role::Dim),
        ));
    }
    if let Some(Item) = App.Notices.Visible() {
        Spans.push(Span::raw("  "));
        Spans.extend(ItemLine(Item, App, false, None).spans);
        if App.Notices.Waiting() > 0 {
            Spans.push(Span::raw(format!(" +{}", App.Notices.Waiting())));
        }
    }
    Frame.render_widget(Paragraph::new(Line::from(Spans)), Area);
}
/// The lobby: the sky clock at the top, under it how to open a Session and
/// how to return to the one selected last. Alone in its tab, the text stands
/// one column in, as the frame of a pane would set it.
fn Lobby(Frame: &mut Frame, App: &mut App, Area: Rect, Alone: bool) {
    let mut Lines = Vec::new();
    // Started in a folder of this device: the key that sends creates a Session there.
    if let Some(Folder) = &App.Folder
        && let Some(Key) = App.Keys.Primary(super::Keys::Action::Send)
    {
        // A folder without a name of its own is named by the last part of its path.
        let Name = match &Folder.Name {
            Some(Name) => Name.as_str(),
            None => match Folder
                .Path
                .rsplit(['/', '\\'])
                .find(|Part| !Part.is_empty())
            {
                Some(Last) => Last,
                None => Folder.Path.as_str(),
            },
        };
        Lines.push(Line::from(App.Locale.T(M::TuiFolderHelp {
            Key,
            Folder: &Safe(Name),
        })));
    }
    Lines.push(Line::from(App.Locale.T(M::TuiEmptyHelp)));
    if App.LastSession.is_some() {
        Lines.push(Line::from(App.Locale.T(M::TuiReturnHelp)));
    }
    let Above = Rect {
        height: Area
            .height
            .saturating_sub(Lines.len().min(Area.height as usize) as u16 + 1),
        ..Area
    };
    let Sky = super::SkyClock::Draw(Frame, App, Above);
    let Text = Below(Area, usize::from(Sky + u16::from(Sky > 0)));
    let Margin = u16::from(Alone).min(Text.width);
    let Inner = Rect {
        x: Text.x + Margin,
        width: Text.width - Margin,
        ..Text
    };
    Frame.render_widget(Paragraph::new(Lines), Inner);
}
/// The lines a pane shows above its Session's transcript.
fn HeaderLines(App: &App, View: &View) -> Vec<Line<'static>> {
    let Some(Session) = View.BoundSession() else {
        return vec![];
    };
    let Snapshot = App
        .Projection(Session)
        .map(|Projection| Projection.State.Snapshot());
    let mut Lines = Vec::new();
    match View {
        View::Run { Run, .. } => {
            if let Some(State) = Snapshot
                .and_then(|Snapshot| Snapshot["Runs"].as_array())
                .and_then(|Runs| Runs.iter().find(|Known| Known["Id"] == Run.as_str()))
                .and_then(|Known| Known["State"].as_str())
            {
                Lines.push(Line(&Present::State(&App.Locale, State)));
            }
            for Approval in Snapshot
                .and_then(|Snapshot| Snapshot["Approvals"].as_array())
                .into_iter()
                .flatten()
                .filter(|Approval| Approval["RunId"] == Run.as_str())
                .filter(|Approval| Approval["Status"] == "Pending")
            {
                let Tool = OptionalText(&Approval["Call"], "Name");
                Lines.push(Line(&[
                    Present::Span("◐ ", Role::Accent),
                    Shown(
                        format!(
                            "{} · {Tool} · F6",
                            App.Locale.T(M::AttentionKind { Kind: "Approval" })
                        ),
                        Role::Accent,
                    ),
                ]));
            }
        }
        View::Job { Job, .. } => {
            if let Some(Summary) = Snapshot
                .and_then(|Snapshot| Snapshot["Jobs"].as_array())
                .and_then(|Jobs| Jobs.iter().find(|Known| Known["Id"] == Job.as_str()))
            {
                let State = OptionalText(Summary, "State");
                let Kind = OptionalText(Summary, "Kind");
                let mut Row = Present::State(&App.Locale, State);
                Row.push(Shown(format!(" · {Kind} · F7"), Role::Dim));
                Lines.push(Line(&Row));
            }
        }
        _ => {}
    }
    // Items about the object the pane shows.
    for Item in App
        .Attention
        .iter()
        .filter(|Item| !matches!(View, View::Session { .. }) && View.Shows(&Item.Subject))
    {
        Lines.push(ItemLine(Item, App, false, None));
    }
    if !Lines.is_empty() {
        Lines.push(Line::default());
    }
    Lines
}
/// What is left of an area under its first lines.
fn Below(Area: Rect, Lines: usize) -> Rect {
    let Taken = Lines.min(Area.height as usize) as u16;
    Rect {
        y: Area.y + Taken,
        height: Area.height - Taken,
        ..Area
    }
}
/// The Recipe of a Session as far as known: from its snapshot, else from the Session list.
fn RecipeOf<'a>(App: &'a App, Session: &str) -> Option<&'a str> {
    match App.Projection(Session) {
        Some(Projection) => Projection.State.Snapshot()["Session"]["Recipe"]["Id"].as_str(),
        None => App
            .Listing
            .iter()
            .find(|Listed| Listed["Id"] == Session)
            .and_then(|Listed| Listed["Recipe"]["Id"].as_str()),
    }
}
/// The frame of a pane. A Session's conversation is titled by its Recipe in
/// the Recipe's colour, then what it is about.
fn PaneFrame(App: &App, View: &View, Focused: bool) -> ratatui::widgets::Block<'static> {
    let View::Session { Session } = View else {
        return Bordered(ViewTitle(App, View), Focused);
    };
    let Look = Style(if Focused { Role::Accent } else { Role::Dim }).add_modifier(Modifier::BOLD);
    let mut Title = Vec::new();
    if let Some(Recipe) = RecipeOf(App, Session) {
        let Role = match App.RecipeColour(Some(Recipe)) {
            Some(Colour) => Role::Colour(Colour),
            None => Role::Strong,
        };
        Title.push(Span::styled(
            Safe(Recipe),
            Style(Role).add_modifier(Modifier::BOLD),
        ));
        Title.push(Span::styled(" · ", Look));
    }
    let About = match App.Titles.get(Session) {
        Some(About) => Safe(About),
        None => Present::ShortId(Session).to_owned(),
    };
    Title.push(Span::styled(About, Look));
    if App.Stopped(Session) {
        Title.push(Span::styled(
            format!(" · {}", App.Locale.T(M::WorkbenchStopped)),
            Look,
        ));
    }
    super::View::FrameWith(Title, Focused)
}
/// The persona of an empty conversation under the sky: the Recipe's avatar
/// in half-block pixels, else a block of its colour, beside its name and
/// description. Returns the rows it took.
fn PersonaCard(Frame: &mut Frame, App: &App, Area: Rect, Recipe: &str) -> u16 {
    let Rows: u16 = if Area.height >= 8 { 8 } else { 4 };
    if Area.height < Rows || Area.width < Rows * 2 + 12 {
        return 0;
    }
    let Columns = Rows * 2;
    let Picture = Rect {
        width: Columns,
        height: Rows,
        ..Area
    };
    let Colour = App.RecipeColour(Some(Recipe));
    match (App.AvatarOf(Recipe), Colour) {
        (Some(Avatar), _) => Avatar.Draw(
            Frame.buffer_mut(),
            Picture,
            super::Style::Ground(),
            App.Depth,
        ),
        (None, Some(Colour)) => {
            let Block = ratatui::widgets::Block::default().style(Style(Role::Colour(Colour)));
            let Fill: Vec<Line<'static>> = (0..Rows / 2)
                .map(|_| {
                    Line::from(Span::styled(
                        "█".repeat(Columns as usize / 2),
                        Style(Role::Colour(Colour)),
                    ))
                })
                .collect();
            let Small = Rect {
                width: Columns / 2,
                height: Rows / 2,
                ..Picture
            };
            Frame.render_widget(Paragraph::new(Fill).block(Block), Small);
        }
        (None, None) => {}
    }
    let Beside = Rect {
        x: Area.x + Columns + 2,
        width: Area.width - Columns - 2,
        height: Rows,
        ..Area
    };
    let Name = match Colour {
        Some(Colour) => Style(Role::Colour(Colour)),
        None => Style(Role::Strong),
    }
    .add_modifier(Modifier::BOLD);
    let mut Lines = vec![Line::from(Span::styled(Safe(Recipe), Name))];
    if let Some(Description) = App
        .RecipeCard(Recipe)
        .and_then(|Card| Card.Description.as_deref())
    {
        let Text = Present::Text::Lines(&Safe(Description));
        Lines.extend(
            Text.Reflow(Beside.width as usize)
                .iter()
                .take(Rows as usize - 1)
                .map(|Row| {
                    Line::from(
                        Row.iter()
                            .map(|Part| Span::styled(Part.Text.clone(), Style(Role::Dim)))
                            .collect::<Vec<_>>(),
                    )
                }),
        );
    }
    Frame.render_widget(Paragraph::new(Lines), Beside);
    Rows
}
fn Pane(Frame: &mut Frame, App: &mut App, Area: Rect, Focused: bool, View: &View) {
    let Block = PaneFrame(App, View, Focused);
    let Inner = Block.inner(Area);
    Frame.render_widget(Block, Area);
    match View {
        View::Lobby => Lobby(Frame, App, Inner, false),
        View::Host => super::Overview::Draw(Frame, App, Inner, Focused),
        View::GatewayUsage => {
            let Width = Inner.width as usize;
            let Result = match &App.UsageView {
                Some(Value) => crate::Gateway::Document(Value, &App.Locale, Some(Width)),
                None => Ok(crate::Present::Text::Lines(
                    &App.Locale.T(M::WorkbenchLoading),
                )),
            };
            let Text = match Result {
                Ok(Text) => Text,
                Err(Error) => crate::Present::Text::Lines(&App.FaultText(&Error)),
            };
            let Rows = Text.Reflow(Width.max(1));
            Frame.render_widget(
                Paragraph::new(
                    Rows.iter()
                        .map(|Row| super::Style::Line(Row))
                        .collect::<Vec<_>>(),
                ),
                Inner,
            );
        }
        _ => {
            let Session = View.BoundSession().expect("A Session view").to_owned();
            let mut Lines = HeaderLines(App, View);
            let Height = (Inner.height as usize).saturating_sub(Lines.len());
            // The focused pane of the selected Session scrolls; the others follow the end.
            let Scrolls = Focused && App.Session.as_deref() == Some(Session.as_str());
            let mut Scroll = App.Scroll;
            let Some(Projection) = App.ProjectionMut(&Session) else {
                Lines.push(Line::from(App.Locale.T(M::WorkbenchLoading)));
                Frame.render_widget(Paragraph::new(Lines), Inner);
                return;
            };
            if matches!(View, View::Session { .. }) && Projection.Transcript.IsEmpty() {
                // Nothing was said yet: the sky clock is at the top, the
                // persona under it, then the pane's own lines.
                let Recipe = Projection.State.Snapshot()["Session"]["Recipe"]["Id"]
                    .as_str()
                    .map(str::to_owned);
                let Card: u16 = if Recipe.is_some() && Inner.height >= 16 {
                    9
                } else {
                    0
                };
                let Above = Rect {
                    height: Inner.height - Card,
                    ..Inner
                };
                let Sky = super::SkyClock::Draw(Frame, App, Above);
                let mut Under = Below(Inner, usize::from(Sky + u16::from(Sky > 0)));
                if let Some(Recipe) = Recipe.filter(|_| Card > 0) {
                    let Taken = PersonaCard(Frame, App, Under, &Recipe);
                    Under = Below(Under, usize::from(Taken + u16::from(Taken > 0)));
                }
                Frame.render_widget(Paragraph::new(Lines), Under);
                return;
            }
            let Added = Projection.Transcript.Reflow(Inner.width as usize);
            let Max = Projection.Transcript.Len().saturating_sub(Height);
            if Scrolls {
                if Scroll > 0 {
                    Scroll = Scroll.saturating_add_signed(Added);
                }
                Scroll = Scroll.min(Max);
            } else {
                Scroll = 0;
            }
            Lines.extend(Projection.Transcript.Window(Max - Scroll, Height));
            if Scrolls {
                App.Scroll = Scroll;
            }
            Frame.render_widget(Paragraph::new(Lines), Inner);
        }
    }
}
