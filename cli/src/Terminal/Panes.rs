//! Draws the workbench: the tab bar, the panes of the selected tab and the
//! attention sidebar.
use super::{
    Controller::App,
    Style::{line, shown, style},
    View::{frame as bordered, safe},
};
use crate::{
    Locale,
    Messages::Message as M,
    Present::{self, Role, dim},
    Views::attentionMark,
    Wire::optionalText,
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
const SIDEBAR_FROM: u16 = 110;
const SIDEBAR_WIDTH: u16 = 36;

fn kindName(kind: &AttentionKind) -> &'static str {
    match kind {
        AttentionKind::Approval => "approval",
        AttentionKind::Decision => "decision",
        AttentionKind::Reconcile => "reconcile",
        AttentionKind::Interrupted => "interrupted",
        AttentionKind::Failed => "failed",
        AttentionKind::Completed => "completed",
    }
}
/// The mark of an attention kind, as the command line's attention list shows it.
fn mark(kind: &AttentionKind) -> Span<'static> {
    let (mark, role) = attentionMark(kind);
    Span::styled(mark, style(role))
}
/// One attention item in words: its kind, its Session and the reason.
pub(super) fn itemText(item: &AttentionItem, locale: &Locale) -> String {
    let mut parts = vec![locale.t(M::AttentionKind {
        kind: kindName(&item.kind),
    })];
    parts.extend(item.subject.sessionId.clone());
    parts.push(item.reason.clone());
    safe(parts.join(" · "))
}
/// How long ago something happened, in the largest whole unit.
fn age(stamp: &str, locale: &Locale) -> Option<String> {
    let at = time::OffsetDateTime::parse(stamp, &time::format_description::well_known::Rfc3339);
    let minutes = (time::OffsetDateTime::now_utc() - at.ok()?).whole_minutes();
    let amount = |count: i64| count.to_string();
    Some(match minutes {
        ..1 => locale.t(M::AgoNow),
        ..60 => locale.t(M::AgoMinutes {
            amount: &amount(minutes),
        }),
        ..1440 => locale.t(M::AgoHours {
            amount: &amount(minutes / 60),
        }),
        _ => locale.t(M::AgoDays {
            amount: &amount(minutes / 1440),
        }),
    })
}
/// One attention item as the sidebar and the attention pane list it: what
/// its Session is about, how it stands unless it completed, and its age at
/// the end of the row when the row has a width.
pub(super) fn itemLine(
    item: &AttentionItem,
    app: &App,
    selected: bool,
    width: Option<usize>,
) -> Line<'static> {
    let mut about = match &item.subject.sessionId {
        Some(session) => match app.titles.get(session) {
            Some(title) => safe(title),
            None => {
                let mut parts: Vec<String> = Vec::new();
                parts.extend(item.recipe.as_ref().map(|recipe| recipe.id.clone()));
                parts.push(Present::shortId(session).to_owned());
                safe(parts.join(" · "))
            }
        },
        None => safe(&item.reason),
    };
    if item.kind != AttentionKind::Completed {
        let kind = app.locale.t(M::AttentionKind {
            kind: kindName(&item.kind),
        });
        about = format!("{kind} · {about}");
    }
    let age = age(&item.createdAt, &app.locale).map_or_else(String::new, |age| format!(" {age}"));
    let about = format!(" {about}");
    // The mark is one column wide.
    let room = width.map_or(SIDEBAR_WIDTH as usize, |width| {
        width.saturating_sub(1 + age.width())
    });
    let mut text = String::new();
    for span in Present::cut(&[Present::plain(&about)], room) {
        text.push_str(&span.text);
    }
    let gap = width.map_or(0, |_| room.saturating_sub(text.width()));
    let (plain, dimmed) = if selected {
        let reversed = Style::default().add_modifier(Modifier::REVERSED);
        (reversed, reversed)
    } else {
        (Style::default(), style(Role::Dim))
    };
    Line::from(vec![
        mark(&item.kind),
        Span::styled(format!("{text}{}", " ".repeat(gap)), plain),
        Span::styled(age, dimmed),
    ])
}
fn viewName(view: &View) -> &'static str {
    match view {
        View::Session { .. } => "session",
        View::Run { .. } => "run",
        View::AgentExecution { .. } => "agentExecution",
        View::Job { .. } => "job",
        View::Attention => "attention",
        View::GatewayUsage => "gatewayUsage",
    }
}
fn viewTitle(app: &App, view: &View) -> String {
    let kind = app.locale.t(M::ViewKind {
        kind: viewName(view),
    });
    let detail = match view {
        View::Session { session } => session.clone(),
        View::Run { run, .. } => run.clone(),
        View::AgentExecution {
            agent, execution, ..
        } => format!("{agent} · {execution}"),
        View::Job { job, .. } => job.clone(),
        View::Attention | View::GatewayUsage => return kind,
    };
    let stopped = match view.session() {
        Some(session) if app.stopped(session) => {
            format!(" · {}", app.locale.t(M::WorkbenchStopped))
        }
        _ => String::new(),
    };
    safe(format!("{kind} · {detail}{stopped}"))
}

pub(super) fn draw(frame: &mut Frame, app: &mut App, area: Rect) {
    let views: Vec<View> = app
        .workbench
        .activeTab()
        .into_iter()
        .flat_map(|tab| tab.views.values().cloned())
        .collect();
    // The attention list is shown once: a tab that shows it has no sidebar beside it.
    let listed = views.iter().any(|view| matches!(view, View::Attention));
    let sidebar = !listed && (area.width >= SIDEBAR_FROM || app.sidebar.is_some());
    let [bar, content] = Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(area);
    tabBar(frame, app, bar);
    let (panes, side) = if sidebar && area.width > SIDEBAR_WIDTH + 10 {
        let [main, side] =
            Layout::horizontal([Constraint::Min(10), Constraint::Length(SIDEBAR_WIDTH)])
                .areas(content);
        (main, Some(side))
    } else {
        (content, None)
    };
    app.paneArea = panes;
    if app.session.is_none() && views.len() == 1 && listed {
        // No Session is selected and the attention view is alone: the lobby has the pane area.
        lobby(frame, app, panes, true);
        return;
    }
    let Some(tab) = app.workbench.activeTab() else {
        // No tab is open: the sky clock has the pane area.
        super::SkyClock::draw(frame, app, panes);
        if let Some(side) = side {
            attentionPanel(frame, app, side);
        }
        return;
    };
    let shown: Vec<_> = tab
        .layout
        .panes(panes)
        .into_iter()
        .filter_map(|pane| Some((pane.rect, pane.isFocused, tab.views.get(&pane.id)?.clone())))
        .collect();
    for (rect, focused, view) in shown {
        pane(frame, app, rect, focused, &view);
    }
    if let Some(side) = side {
        attentionPanel(frame, app, side);
    }
}
fn tabBar(frame: &mut Frame, app: &App, area: Rect) {
    let workbench = &app.workbench;
    let mut spans = Vec::new();
    if let Some(space) = workbench.activeSpace() {
        let position = workbench
            .spaces
            .iter()
            .position(|known| known.id == space.id)
            .expect("The active space is listed")
            + 1;
        spans.push(Span::styled(
            format!("◆{position}/{} ", workbench.spaces.len()),
            style(Role::Accent),
        ));
    }
    let active = workbench.activeTab().map(|tab| tab.id.clone());
    for (index, tab) in workbench.listedTabs().into_iter().enumerate() {
        let style = if active.as_deref() == Some(tab.id.as_str()) {
            Style::default().add_modifier(Modifier::REVERSED)
        } else {
            Style::default()
        };
        spans.push(Span::styled(
            format!(" {}:{} ", index + 1, safe(&tab.name)),
            style,
        ));
        if let Some(kind) = Workbench::rollup(tab, &app.attention) {
            spans.push(mark(&kind));
        }
    }
    let settled = workbench.tabs().filter(|tab| tab.settled.is_some()).count();
    if settled > 0 {
        spans.push(Span::styled(
            format!(
                "  {}",
                app.locale.t(M::WorkbenchSettled {
                    count: settled as u64
                })
            ),
            style(Role::Dim),
        ));
    }
    if let Some(item) = app.notices.visible() {
        spans.push(Span::raw("  "));
        spans.extend(itemLine(item, app, false, None).spans);
        if app.notices.waiting() > 0 {
            spans.push(Span::raw(format!(" +{}", app.notices.waiting())));
        }
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}
fn attentionLines(app: &App, height: usize, width: usize) -> Vec<Line<'static>> {
    if app.attention.is_empty() {
        return vec![line(&[dim(app.locale.t(M::AttentionClear))])];
    }
    // The selection stays in sight.
    let skip = app
        .sidebar
        .map_or(0, |selected| (selected + 1).saturating_sub(height));
    app.activity()
        .into_iter()
        .enumerate()
        .skip(skip)
        .take(height)
        .map(|(index, item)| itemLine(item, app, app.sidebar == Some(index), Some(width)))
        .collect()
}
fn attentionPanel(frame: &mut Frame, app: &App, area: Rect) {
    let block = bordered(app.locale.t(M::AttentionTitle), app.sidebar.is_some());
    let inner = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(
        Paragraph::new(attentionLines(
            app,
            inner.height as usize,
            inner.width as usize,
        )),
        inner,
    );
}
/// The lobby, where no Session is selected: the sky clock at the top, under it
/// what asks for attention and how to open a Session. Alone in its tab it has
/// the pane area and names its list; in a pane the frame names it.
fn lobby(frame: &mut Frame, app: &mut App, area: Rect, alone: bool) {
    let heading = usize::from(alone);
    // How to open a Session, and how to return to the one selected last.
    let help = 1 + usize::from(app.lastSession.is_some());
    // The list has the rows it needs, the sky the rest and a line between them. A long list
    // leaves the sky its least height and shows the rows that remain.
    let needed = heading + app.activity().len().max(1) + 1 + help;
    let spared = (area.height as usize).saturating_sub(super::SkyClock::ROWS_LEAST as usize + 1);
    let taken = if spared >= heading + 2 + help {
        needed.min(spared)
    } else {
        needed
    };
    let above = Rect {
        height: area
            .height
            .saturating_sub(taken.min(area.height as usize) as u16 + 1),
        ..area
    };
    let sky = super::SkyClock::draw(frame, app, above);
    let text = below(area, usize::from(sky + u16::from(sky > 0)));
    let mut lines = Vec::new();
    if alone {
        lines.push(line(&[Present::span(
            app.locale.t(M::AttentionTitle),
            Role::Strong,
        )]));
    }
    lines.extend(attentionLines(
        app,
        (text.height as usize)
            .saturating_sub(heading + 1 + help)
            .max(1),
        (text.width as usize).saturating_sub(usize::from(alone)),
    ));
    lines.push(Line::default());
    lines.push(Line::from(app.locale.t(M::TuiEmptyHelp)));
    if app.lastSession.is_some() {
        lines.push(Line::from(app.locale.t(M::TuiReturnHelp)));
    }
    // Alone, the text stands one column in, as the frame of a pane would set it.
    let margin = u16::from(alone).min(text.width);
    let inner = Rect {
        x: text.x + margin,
        width: text.width - margin,
        ..text
    };
    frame.render_widget(Paragraph::new(lines), inner);
}
/// The lines a pane shows above its Session's transcript.
fn headerLines(app: &App, view: &View) -> Vec<Line<'static>> {
    let Some(session) = view.session() else {
        return vec![];
    };
    let snapshot = app
        .projection(session)
        .map(|projection| projection.State.Snapshot());
    let mut lines = Vec::new();
    match view {
        View::Run { run, .. } => {
            if let Some(state) = snapshot
                .and_then(|snapshot| snapshot["runs"].as_array())
                .and_then(|runs| runs.iter().find(|known| known["id"] == run.as_str()))
                .and_then(|known| known["state"].as_str())
            {
                lines.push(line(&Present::state(&app.locale, state)));
            }
            for approval in snapshot
                .and_then(|snapshot| snapshot["approvals"].as_array())
                .into_iter()
                .flatten()
                .filter(|approval| approval["runId"] == run.as_str())
                .filter(|approval| approval["status"] == "pending")
            {
                let tool = optionalText(&approval["call"], "name");
                lines.push(line(&[
                    Present::span("◐ ", Role::Accent),
                    shown(
                        format!(
                            "{} · {tool} · F6",
                            app.locale.t(M::AttentionKind { kind: "approval" })
                        ),
                        Role::Accent,
                    ),
                ]));
            }
        }
        View::Job { job, .. } => {
            if let Some(summary) = snapshot
                .and_then(|snapshot| snapshot["jobs"].as_array())
                .and_then(|jobs| jobs.iter().find(|known| known["id"] == job.as_str()))
            {
                let state = optionalText(summary, "state");
                let kind = optionalText(summary, "kind");
                let mut row = Present::state(&app.locale, state);
                row.push(shown(format!(" · {kind} · F7"), Role::Dim));
                lines.push(line(&row));
            }
        }
        _ => {}
    }
    // Items about the object the pane shows.
    for item in app
        .attention
        .iter()
        .filter(|item| !matches!(view, View::Session { .. }) && view.shows(&item.subject))
    {
        lines.push(itemLine(item, app, false, None));
    }
    if !lines.is_empty() {
        lines.push(Line::default());
    }
    lines
}
/// What is left of an area under its first lines.
fn below(area: Rect, lines: usize) -> Rect {
    let taken = lines.min(area.height as usize) as u16;
    Rect {
        y: area.y + taken,
        height: area.height - taken,
        ..area
    }
}
fn pane(frame: &mut Frame, app: &mut App, area: Rect, focused: bool, view: &View) {
    let block = bordered(viewTitle(app, view), focused);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    match view {
        View::Attention => {
            if app.session.is_none() {
                lobby(frame, app, inner, false);
            } else {
                let lines = attentionLines(app, inner.height as usize, inner.width as usize);
                frame.render_widget(Paragraph::new(lines), inner);
            }
        }
        View::GatewayUsage => {
            let width = inner.width as usize;
            let result = match &app.usageView {
                Some(value) => crate::Gateway::document(value, &app.locale, Some(width)),
                None => Ok(crate::Present::Text::lines(
                    &app.locale.t(M::WorkbenchLoading),
                )),
            };
            let text = match result {
                Ok(text) => text,
                Err(error) => crate::Present::Text::lines(&app.faultText(&error)),
            };
            let rows = text.reflow(width.max(1));
            frame.render_widget(
                Paragraph::new(
                    rows.iter()
                        .map(|row| super::Style::line(row))
                        .collect::<Vec<_>>(),
                ),
                inner,
            );
        }
        _ => {
            let session = view.session().expect("A Session view").to_owned();
            let mut lines = headerLines(app, view);
            let height = (inner.height as usize).saturating_sub(lines.len());
            // The focused pane of the selected Session scrolls; the others follow the end.
            let scrolls = focused && app.session.as_deref() == Some(session.as_str());
            let mut scroll = app.scroll;
            let Some(projection) = app.projectionMut(&session) else {
                lines.push(Line::from(app.locale.t(M::WorkbenchLoading)));
                frame.render_widget(Paragraph::new(lines), inner);
                return;
            };
            if matches!(view, View::Session { .. }) && projection.transcript.isEmpty() {
                // Nothing was said yet: the sky clock is at the top, the pane's own lines under it.
                let sky = super::SkyClock::draw(frame, app, inner);
                let under = below(inner, usize::from(sky + u16::from(sky > 0)));
                frame.render_widget(Paragraph::new(lines), under);
                return;
            }
            let added = projection.transcript.reflow(inner.width as usize);
            let max = projection.transcript.len().saturating_sub(height);
            if scrolls {
                if scroll > 0 {
                    scroll = scroll.saturating_add_signed(added);
                }
                scroll = scroll.min(max);
            } else {
                scroll = 0;
            }
            lines.extend(projection.transcript.window(max - scroll, height));
            if scrolls {
                app.scroll = scroll;
            }
            frame.render_widget(Paragraph::new(lines), inner);
        }
    }
}
