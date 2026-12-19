//! Draws the workbench: the tab bar, the panes of the selected tab and the
//! attention sidebar.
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
    Present::{self, Dim, Role},
    Views::AttentionMark,
    Wire::OptionalText,
    Workbench::{View, Workbench},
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

/// Wide enough for the sidebar beside the panes without asking for it.
const SidebarFrom: u16 = 110;
const SidebarWidth: u16 = 36;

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
fn Age(Stamp: &str, Locale: &Locale) -> Option<String> {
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
    let Room = Width.map_or(SidebarWidth as usize, |Width| {
        Width.saturating_sub(1 + Age.width())
    });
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
        View::Attention => "Attention",
        View::GatewayUsage => "GatewayUsage",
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
        View::Attention | View::GatewayUsage => return Kind,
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
    let Views: Vec<View> = App
        .Workbench
        .ActiveTab()
        .into_iter()
        .flat_map(|Tab| Tab.Views.values().cloned())
        .collect();
    // The attention list is shown once: a tab that shows it has no sidebar beside it.
    let Listed = Views.iter().any(|View| matches!(View, View::Attention));
    let Sidebar = !Listed && (Area.width >= SidebarFrom || App.Sidebar.is_some());
    let [Bar, Content] = Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(Area);
    TabBar(Frame, App, Bar);
    let (Panes, Side) = if Sidebar && Area.width > SidebarWidth + 10 {
        let [Main, Side] =
            Layout::horizontal([Constraint::Min(10), Constraint::Length(SidebarWidth)])
                .areas(Content);
        (Main, Some(Side))
    } else {
        (Content, None)
    };
    App.PaneArea = Panes;
    if App.Session.is_none() && Views.len() == 1 && Listed {
        // No Session is selected and the attention view is alone: the lobby has the pane area.
        Lobby(Frame, App, Panes, true);
        return;
    }
    let Some(Tab) = App.Workbench.ActiveTab() else {
        // No tab is open: the sky clock has the pane area.
        super::SkyClock::Draw(Frame, App, Panes);
        if let Some(Side) = Side {
            AttentionPanel(Frame, App, Side);
        }
        return;
    };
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
    if let Some(Side) = Side {
        AttentionPanel(Frame, App, Side);
    }
}
fn TabBar(Frame: &mut Frame, App: &App, Area: Rect) {
    let Workbench = &App.Workbench;
    let mut Spans = Vec::new();
    if let Some(Space) = Workbench.ActiveSpace() {
        let Position = Workbench
            .Spaces
            .iter()
            .position(|Known| Known.Id == Space.Id)
            .expect("The active space is listed")
            + 1;
        Spans.push(Span::styled(
            format!("◆{Position}/{} ", Workbench.Spaces.len()),
            Style(Role::Accent),
        ));
    }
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
        if let Some(Kind) = Workbench::Rollup(Tab, &App.Attention) {
            Spans.push(Mark(&Kind));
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
fn AttentionLines(App: &App, Height: usize, Width: usize) -> Vec<Line<'static>> {
    if App.Attention.is_empty() {
        return vec![Line(&[Dim(App.Locale.T(M::AttentionClear))])];
    }
    // The selection stays in sight.
    let Skip = App
        .Sidebar
        .map_or(0, |Selected| (Selected + 1).saturating_sub(Height));
    App.Activity()
        .into_iter()
        .enumerate()
        .skip(Skip)
        .take(Height)
        .map(|(Index, Item)| ItemLine(Item, App, App.Sidebar == Some(Index), Some(Width)))
        .collect()
}
fn AttentionPanel(Frame: &mut Frame, App: &App, Area: Rect) {
    let Block = Bordered(App.Locale.T(M::AttentionTitle), App.Sidebar.is_some());
    let Inner = Block.inner(Area);
    Frame.render_widget(Block, Area);
    Frame.render_widget(
        Paragraph::new(AttentionLines(
            App,
            Inner.height as usize,
            Inner.width as usize,
        )),
        Inner,
    );
}
/// The lobby, where no Session is selected: the sky clock at the top, under it
/// what asks for attention and how to open a Session. Alone in its tab it has
/// the pane area and names its list; in a pane the frame names it.
fn Lobby(Frame: &mut Frame, App: &mut App, Area: Rect, Alone: bool) {
    let Heading = usize::from(Alone);
    // How to open a Session, and how to return to the one selected last.
    let Help = 1 + usize::from(App.LastSession.is_some());
    // The list has the rows it needs, the sky the rest and a line between them. A long list
    // leaves the sky its least height and shows the rows that remain.
    let Needed = Heading + App.Activity().len().max(1) + 1 + Help;
    let Spared = (Area.height as usize).saturating_sub(super::SkyClock::RowsLeast as usize + 1);
    let Taken = if Spared >= Heading + 2 + Help {
        Needed.min(Spared)
    } else {
        Needed
    };
    let Above = Rect {
        height: Area
            .height
            .saturating_sub(Taken.min(Area.height as usize) as u16 + 1),
        ..Area
    };
    let Sky = super::SkyClock::Draw(Frame, App, Above);
    let Text = Below(Area, usize::from(Sky + u16::from(Sky > 0)));
    let mut Lines = Vec::new();
    if Alone {
        Lines.push(Line(&[Present::Span(
            App.Locale.T(M::AttentionTitle),
            Role::Strong,
        )]));
    }
    Lines.extend(AttentionLines(
        App,
        (Text.height as usize)
            .saturating_sub(Heading + 1 + Help)
            .max(1),
        (Text.width as usize).saturating_sub(usize::from(Alone)),
    ));
    Lines.push(Line::default());
    Lines.push(Line::from(App.Locale.T(M::TuiEmptyHelp)));
    if App.LastSession.is_some() {
        Lines.push(Line::from(App.Locale.T(M::TuiReturnHelp)));
    }
    // Alone, the text stands one column in, as the frame of a pane would set it.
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
fn Pane(Frame: &mut Frame, App: &mut App, Area: Rect, Focused: bool, View: &View) {
    let Block = Bordered(ViewTitle(App, View), Focused);
    let Inner = Block.inner(Area);
    Frame.render_widget(Block, Area);
    match View {
        View::Attention => {
            if App.Session.is_none() {
                Lobby(Frame, App, Inner, false);
            } else {
                let Lines = AttentionLines(App, Inner.height as usize, Inner.width as usize);
                Frame.render_widget(Paragraph::new(Lines), Inner);
            }
        }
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
                // Nothing was said yet: the sky clock is at the top, the pane's own lines under it.
                let Sky = super::SkyClock::Draw(Frame, App, Inner);
                let Under = Below(Inner, usize::from(Sky + u16::from(Sky > 0)));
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
