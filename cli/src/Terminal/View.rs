use super::{
    Controller::{App, Dialog},
    Editor::{position, rows, visible},
    Style::{line, paragraph, shown, style},
};
use crate::{
    Messages::Message as M,
    Present::{self, Role, Row, Table, Text, dim, plain, span},
    Transport::Result,
};
use ArmillaryProtocol::ApprovalMode;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::Modifier,
    text::Line,
    widgets::{Block, Borders, Clear, Padding, Paragraph},
};

use std::collections::BTreeSet;

/// Rows laid out for a width: wrapped by display width and windowed by a
/// scroll offset.
#[derive(Default)]
pub struct Document {
    text: Text,
    userRows: BTreeSet<usize>,
    width: usize,
    lines: Vec<(Row, bool)>,
    dirty: bool,
}
impl Document {
    pub fn set(&mut self, text: Text) {
        self.setTranscript(text, BTreeSet::new());
    }
    pub(super) fn setTranscript(&mut self, text: Text, userRows: BTreeSet<usize>) {
        if self.text != text || self.userRows != userRows {
            self.text = text;
            self.userRows = userRows;
            self.dirty = true;
        }
    }
    /// Lays the rows out for `width` and returns how many lines were added
    /// at an unchanged width.
    pub fn reflow(&mut self, width: usize) -> isize {
        let width = width.max(1);
        let sameWidth = width == self.width;
        let before = self.lines.len();
        if !sameWidth || self.dirty {
            self.lines.clear();
            for index in 0..self.text.rows.len() {
                let user = self.userRows.contains(&index);
                // Leave room for a full-width character beside the two-column gutter.
                let gutter = user && width >= 4;
                let columns = if gutter { width - 2 } else { width };
                for mut row in self.text.reflowRow(index, columns) {
                    if gutter {
                        row.insert(0, dim("▏ "));
                    }
                    self.lines.push((row, user));
                }
            }
            self.width = width;
            self.dirty = false;
        }
        if sameWidth {
            self.lines.len() as isize - before as isize
        } else {
            0
        }
    }
    pub fn len(&self) -> usize {
        self.lines.len()
    }
    pub fn isEmpty(&self) -> bool {
        self.text.rows.is_empty()
    }
    pub fn window(&self, offset: usize, height: usize) -> Vec<Line<'static>> {
        self.lines
            .iter()
            .skip(offset)
            .take(height)
            .map(|(row, user)| {
                if *user {
                    super::Style::userLine(row, self.width)
                } else {
                    line(row)
                }
            })
            .collect()
    }
}
/// A screen narrower or lower than this gives a dialog all of it.
const DIALOG_MARGIN_FROM: (u16, u16) = (50, 14);
/// The inner width a dialog has at least, when the screen allows it.
const DIALOG_LEAST: usize = 40;
/// The widest a dialog's running text is laid out.
const PROSE_MOST: usize = 88;
/// The mark of the selected row of a list, and the room it takes.
const SELECTED: &str = "› ";
const UNSELECTED: &str = "  ";

/// A bordered box: accent when it has the focus, dim otherwise.
pub(super) fn frame(title: String, focused: bool) -> Block<'static> {
    let look = style(if focused { Role::Accent } else { Role::Dim });
    Block::default()
        .style(style(Role::Plain))
        .title(Line::styled(
            format!(" {title} "),
            look.add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(look)
}
pub(super) fn panel(title: String) -> Block<'static> {
    frame(title, true)
}
pub(super) fn safe(value: impl AsRef<str>) -> String {
    visible(value.as_ref())
}
/// The first screen line: the product, the state of the active Run, the
/// workspace and worktree of the selected Session, and the Host at the end.
fn header(app: &App, width: usize) -> Line<'static> {
    let locale = &app.locale;
    let active = app.activeRun();
    let glyph = if active.is_some() {
        ["✦", "☾", "✦", "☽"][(app.tick / 3 % 4) as usize]
    } else {
        "✦"
    };
    let mut row = vec![
        span(format!("{glyph} Armillary CLI"), Role::Accent),
        plain("  "),
    ];
    // A Session without an active Run is idle.
    match active.and_then(|run| run["state"].as_str()) {
        Some(code) => row.extend(Present::state(locale, code)),
        None => row.push(dim(locale.t(M::TuiIdle))),
    }
    // No snapshot is loaded until a Session is selected.
    if let Some(session) = app.snapshot().map(|snapshot| &snapshot["session"]) {
        if let Some(name) = session["name"].as_str() {
            row.extend([dim(" · "), shown(name, Role::Strong)]);
        }
        if let Ok(place) = crate::Views::place(session) {
            row.extend([dim(" · "), shown(place, Role::Plain)]);
        }
        if app.folderOffline(session) {
            row.extend([dim(" · "), span(locale.t(M::ComputerOffline), Role::Warn)]);
        }
        if let Some(worktree) = session.get("worktree") {
            row.extend([
                dim(" · "),
                shown(crate::Wire::optionalText(worktree, "name"), Role::Plain),
                shown(
                    format!(" · {}", crate::Wire::optionalText(worktree, "branch")),
                    Role::Dim,
                ),
            ]);
        }
    }
    // Tuned controls mark the Session; their values are in the settings dialog.
    let tuned = app
        .snapshot()
        .and_then(|snapshot| snapshot["settings"]["controls"].as_object())
        .map_or(0, |controls| controls.len());
    if tuned > 0 {
        row.extend([
            dim(" · "),
            span(
                locale.t(M::SettingsTunedCount {
                    count: tuned as u64,
                }),
                Role::Accent,
            ),
        ]);
    }
    if app
        .snapshot()
        .is_some_and(|snapshot| snapshot["session"]["anonymous"] == true)
    {
        row.extend([dim(" · "), span(locale.t(M::AnonymousSession), Role::Warn)]);
    }
    let mode = match app.approvalMode() {
        ApprovalMode::Ask => None,
        ApprovalMode::Auto => Some((M::ApprovalModeAuto, Role::Warn)),
        ApprovalMode::ApproveAll => Some((M::ApprovalModeApproveAll, Role::Warn)),
        ApprovalMode::Plan => Some((M::ApprovalModePlan, Role::Accent)),
    };
    if let Some((name, role)) = mode {
        row.extend([dim(" · "), span(locale.t(name), role)]);
    }
    let host = crate::App::hostLabel(locale, app.local.then_some(app.host.as_str()), &app.host);
    let host = shown(host, Role::Dim);
    let taken = Present::width(&row) + Present::width(std::slice::from_ref(&host));
    // The Host is the first thing a narrow line gives up.
    if taken + 2 <= width {
        row.extend([plain(" ".repeat(width - taken)), host]);
    }
    line(&row)
}
/// The line under the panes: what asks for an action, else the last notice,
/// else that a request is in progress.
fn status(app: &App) -> Option<Line<'static>> {
    let locale = &app.locale;
    let notice = if app.pending {
        span(locale.t(M::SubmissionUncertain), Role::Warn)
    } else if !app.notice.is_empty() {
        shown(&app.notice, Role::Plain)
    } else if app.busy() {
        dim(locale.t(M::TuiBusy))
    } else {
        return None;
    };
    Some(line(&[notice]))
}
pub(crate) fn draw(frame: &mut Frame, app: &mut App) {
    let theme = match app.dialog {
        Dialog::Theme(index) => super::Theme::Theme::ALL[index],
        _ => app.theme,
    };
    // The choice under the cursor is shown before it is taken.
    let kept = app.depth;
    if let Dialog::ColorMode(index) = app.dialog {
        app.depth = super::Preferences::COLOR_MODES[index]
            .1
            .unwrap_or_else(crate::Present::Depth::detected);
    }
    super::Style::withPalette(theme.palette(app.depth), || drawWorkbench(frame, app));
    app.depth = kept;
}
fn drawWorkbench(frame: &mut Frame, app: &mut App) {
    frame.render_widget(Block::default().style(style(Role::Plain)), frame.area());
    let area = frame.area();
    let notice = status(app);
    let regions = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(u16::from(notice.is_some())),
        Constraint::Length(6),
        Constraint::Length(1),
    ])
    .split(area);
    frame.render_widget(
        Paragraph::new(header(app, regions[0].width as usize)),
        regions[0],
    );
    super::Panes::draw(frame, app, regions[1]);
    if let Some(notice) = notice {
        frame.render_widget(Paragraph::new(notice), regions[2]);
    }
    let writing = matches!(app.dialog, Dialog::None);
    let inputTitle = match &app.session {
        Some(id) => format!(
            "{} · {}",
            app.locale.t(M::TuiMessageInput),
            crate::Present::shortId(id)
        ),
        None => app.locale.t(M::TuiMessageInput),
    };
    let inputTitle = match &app.vim {
        Some(vim) if vim.normal => format!("{inputTitle} · {}", app.locale.t(M::TuiVimNormal)),
        _ => inputTitle,
    };
    let mut input = self::frame(inputTitle, writing).title_bottom(
        line(&[dim(format!(" {} ", app.keys.essentials(&app.locale)))]).right_aligned(),
    );
    if let Some(color) = app.preferences.color() {
        input = input.border_style(style(Role::Plain).fg(color));
    }
    let editorArea = input.inner(regions[3]);
    frame.render_widget(input, regions[3]);
    app.inputWidth = (editorArea.width as usize).max(1);
    let text = &app.editor.buffer.text;
    let lines = rows(text, app.inputWidth);
    let (row, column) = position(text, &lines, app.editor.buffer.cursor);
    let start = row.saturating_sub((editorArea.height as usize).saturating_sub(1));
    let visibleLines: Vec<Line<'static>> = lines
        .iter()
        .skip(start)
        .take(editorArea.height as usize)
        .map(|range| Line::from(visible(&text[range.clone()])))
        .collect();
    frame.render_widget(Paragraph::new(visibleLines), editorArea);
    if writing && editorArea.width > 0 && editorArea.height > 0 {
        frame.set_cursor_position((
            editorArea.x + column.min(editorArea.width.saturating_sub(1) as usize) as u16,
            editorArea.y + (row - start) as u16,
        ));
    }
    frame.render_widget(
        Paragraph::new(line(&[if app.preferences.statusLine.is_some() {
            shown(&app.statusLine.text, Role::Dim)
        } else {
            dim(app.locale.t(M::TuiHint))
        }])),
        regions[4],
    );
    if !writing {
        dialog(frame, app, area);
    } else if app.suggesting() {
        let choices = app.choices();
        if choices.is_empty() {
            return;
        }
        let selected = app.menuIndex(choices.len());
        let count = choices
            .len()
            .min(5)
            .min(regions[1].height.saturating_sub(2) as usize);
        if count > 0 {
            let rect = Rect::new(
                area.x,
                regions[1].bottom() - count as u16 - 2,
                area.width,
                count as u16 + 2,
            );
            frame.render_widget(Clear, rect);
            let rows = choices
                .iter()
                .enumerate()
                .skip((selected + 1).saturating_sub(count))
                .take(count)
                .map(|(i, c)| {
                    line(&[
                        plain(
                            if app.menuSelection == Some(i)
                                || (app.editor.buffer.text == "/" && i == selected)
                            {
                                SELECTED
                            } else {
                                UNSELECTED
                            },
                        ),
                        shown(&c.command, Role::Accent),
                        plain("  "),
                        shown(&c.label, Role::Plain),
                    ])
                })
                .collect::<Vec<_>>();
            frame.render_widget(
                Paragraph::new(rows).block(panel(app.locale.t(M::Commands))),
                rect,
            );
        }
    }
}
/// What a dialog shows: rows that stay in place, rows that scroll, and the
/// scrolling row that must stay in sight.
#[derive(Default)]
struct Body {
    head: Text,
    rows: Text,
    focus: Option<usize>,
}
impl Body {
    /// Text without layout of its own, one row per line.
    fn plain(text: &str) -> Self {
        let mut rows = Text::default();
        paragraph(&mut rows, text, Role::Plain);
        Self {
            rows,
            ..Self::default()
        }
    }
    fn structured(rows: Text) -> Self {
        Self {
            rows,
            ..Self::default()
        }
    }
    /// A table whose rows can be selected: the header stays in place and
    /// the selected row carries the mark and is bold.
    fn list(table: &Table, selected: usize, limit: usize, empty: String) -> Self {
        let mut body = Self::default();
        if table.len() == 0 {
            body.rows.row(vec![dim(empty)]);
            return body;
        }
        let mut rows = table
            .rows(Some(limit.saturating_sub(SELECTED.len())))
            .into_iter();
        // A row of a list stays one row: what does not fit is cut.
        if let Some(header) = rows.next() {
            let mut row = vec![plain(UNSELECTED)];
            row.extend(header);
            body.head.row(Present::cut(&row, limit));
        }
        for (index, cells) in rows.enumerate() {
            let chosen = index == selected;
            let mut row = vec![if chosen {
                span(SELECTED, Role::Accent)
            } else {
                plain(UNSELECTED)
            }];
            row.extend(cells.into_iter().map(|mut cell| {
                if chosen && cell.role == Role::Plain {
                    cell.role = Role::Strong;
                }
                cell
            }));
            body.rows.row(Present::cut(&row, limit));
        }
        body.focus = Some(selected);
        body
    }
}
/// The title, the keys and the body of the open dialog.
fn content(app: &App, limit: usize) -> (String, String, Result<Body>) {
    let locale = &app.locale;
    let keys = |message: M<'_>| locale.t(message);
    let scrolls = keys(M::DialogKeys);
    match &app.dialog {
        Dialog::None | Dialog::Terminal => (String::new(), String::new(), Ok(Body::default())),
        Dialog::CancelJob(id) => (
            locale.t(M::CancelJob),
            keys(M::TuiConfirmKeys),
            Ok(Body::plain(id)),
        ),
        Dialog::Menu
        | Dialog::Theme(_)
        | Dialog::Language(_)
        | Dialog::ColorMode(_)
        | Dialog::DraftKinds
        | Dialog::DraftObjects
        | Dialog::NewRecipe
        | Dialog::NewWorkspace(_) => {
            let (title, choices, selected) = match &app.dialog {
                Dialog::Menu => {
                    let choices = app.choices();
                    let selected = app.menuIndex(choices.len());
                    (
                        format!("{} · {}", locale.t(M::Commands), safe(&app.menuQuery)),
                        choices
                            .into_iter()
                            .map(|c| format!("{}  {}", c.label, c.command))
                            .collect::<Vec<_>>(),
                        selected,
                    )
                }
                Dialog::Theme(index) => (
                    locale.t(M::TuiTheme),
                    super::Theme::Theme::ALL
                        .iter()
                        .map(|theme| theme.label(locale))
                        .collect(),
                    *index,
                ),
                Dialog::Language(index) => (
                    locale.t(M::Language),
                    ArmillaryProtocol::Locales
                        .iter()
                        .map(|row| row.1.to_owned())
                        .collect(),
                    *index,
                ),
                Dialog::ColorMode(index) => (
                    locale.t(M::TuiColorMode),
                    [
                        M::TuiColorModeAuto,
                        M::TuiColorModeFull,
                        M::TuiColorModeIndexed,
                    ]
                    .map(|mode| locale.t(mode))
                    .into(),
                    *index,
                ),
                Dialog::DraftKinds => (
                    locale.t(M::RecipeEditorTitle),
                    crate::ModelEditor::KIND_NAMES
                        .iter()
                        .map(|kind| kind.to_string())
                        .chain(std::iter::once(locale.t(M::RecipeEditorShow)))
                        .collect(),
                    app.selected,
                ),
                Dialog::DraftObjects => (
                    locale.t(M::ConfigSelect),
                    app.draftObjects.iter().map(|r| r.id.clone()).collect(),
                    app.selected,
                ),
                Dialog::NewRecipe => (
                    locale.t(M::Recipe),
                    app.creationRecipes.iter().map(|r| r.id.clone()).collect(),
                    app.selected,
                ),
                _ => (
                    locale.t(M::Workspace),
                    app.creationWorkspaces.clone(),
                    app.selected,
                ),
            };
            let mut body = Body::default();
            for (i, option) in choices.iter().enumerate() {
                body.rows.row(Present::cut(
                    &[
                        plain(if i == selected { SELECTED } else { UNSELECTED }),
                        shown(option, Role::Plain),
                    ],
                    limit,
                ));
            }
            if choices.is_empty() {
                body.rows.row(vec![dim(if app.busy() {
                    locale.t(M::Loading)
                } else {
                    locale.t(M::TuiNoMatches)
                })]);
            }
            body.focus = Some(selected);
            (
                title,
                keys(match app.dialog {
                    Dialog::Menu => M::TuiMenuKeys,
                    Dialog::Theme(_) | Dialog::ColorMode(_) => M::TuiThemeKeys,
                    _ => M::TuiSelectKeys,
                }),
                Ok(body),
            )
        }
        Dialog::Sessions => (
            locale.t(M::Sessions),
            keys(M::TuiSessionKeys),
            crate::Views::sessionTable(locale, app.sessions.iter().map(|session| &session.view))
                .map(|table| Body::list(&table, app.selected, limit, locale.t(M::TuiEmptyHelp))),
        ),
        Dialog::Tasks => (
            locale.t(M::Jobs),
            keys(M::JobListKeys),
            crate::Views::jobTable(locale, &app.taskList)
                .map(|table| Body::list(&table, app.taskSelected, limit, locale.t(M::JobEmpty))),
        ),
        Dialog::Job => (locale.t(M::Job), keys(M::JobDetailKeys), jobBody(app)),
        Dialog::Activity => (
            locale.t(M::WorkflowActivity),
            keys(M::ActivityKeys),
            activityBody(app),
        ),
        Dialog::GatewaySecret => (
            locale.t(M::GatewaySecretSet),
            keys(M::GatewaySecretKeys),
            Ok(gatewaySecretBody(app)),
        ),
        Dialog::Help => (locale.t(M::Help), scrolls, Ok(helpBody(app))),
        Dialog::Approval(approval) => (
            locale.t(M::Approve),
            keys(if approval.get("suggestedRules").is_some() {
                M::TuiApprovalRuleKeys
            } else {
                M::TuiApprovalKeys
            }),
            approvalBody(app, approval),
        ),
        Dialog::Dialogue(dialogue) => (
            locale.t(if dialogue.question().is_some() {
                M::ToolAskUser
            } else {
                M::ToolExitPlan
            }),
            keys(if dialogue.question().is_some() {
                M::TuiQuestionKeys
            } else {
                M::TuiPlanKeys
            }),
            dialogueBody(app, dialogue),
        ),
        Dialog::Resolution => (
            locale.t(M::RunResolve),
            keys(M::TuiResolveKeys),
            resolutionBody(app),
        ),
        Dialog::Close => (
            locale.t(M::Close),
            keys(M::TuiCloseKeys),
            Ok(closeBody(app)),
        ),
        Dialog::Worktrees => (
            locale.t(M::Worktrees),
            keys(M::WorktreeKeys),
            Ok(worktreesBody(app, limit)),
        ),
        Dialog::WorktreeRemove(view) => (
            locale.t(M::WorktreeRemove),
            keys(M::WorktreeConfirmKeys),
            Ok(worktreeRemoveBody(app, view)),
        ),
        Dialog::Inputs => (
            locale.t(M::Inputs),
            keys(M::InputKeys),
            app.inputDocument().map(|text| Body::plain(&text)),
        ),
        Dialog::Context => (
            locale.t(M::TuiContextUsage),
            scrolls,
            crate::Context::format(
                app.snapshot()
                    .map_or(&serde_json::Value::Null, |s| &s["contextMeasurement"]),
                locale,
            )
            .map(|text| match text {
                Some(detail) => Body::plain(&detail),
                None => Body::plain(&locale.t(M::TuiContextEmpty)),
            }),
        ),
        Dialog::Page => match &app.page {
            Some(page) => {
                let mut text = page.text.clone();
                if let Some(start) = page.told {
                    // One more line every 300 ms.
                    text.rows
                        .truncate((app.tick.wrapping_sub(start) / 3) as usize + 1);
                }
                (page.title.clone(), scrolls, Ok(Body::structured(text)))
            }
            None => (String::new(), scrolls, Ok(Body::default())),
        },
        Dialog::Settings => settingsDialog(app, limit),
        Dialog::Skills => (
            locale.t(M::SkillCommands),
            scrolls,
            crate::Views::Resources::skills(app.snapshot(), locale, Some(limit))
                .map(Body::structured),
        ),
        module => {
            let (title, text) = moduleText(app, module, limit);
            (
                title,
                if matches!(module, Dialog::ModelEditor) {
                    keys(M::TuiDraftKeys)
                } else {
                    scrolls
                },
                text.map(Body::structured),
            )
        }
    }
}
/// Title and text of a dialog that shows a module's shared view.
fn moduleText(app: &App, dialog: &Dialog, limit: usize) -> (String, Result<Text>) {
    use crate::Views::Resources as views;
    fn resource<V>(
        app: &App,
        view: &Option<V>,
        placeholder: M<'_>,
        width: usize,
        present: fn(&V, &crate::Locale, Option<usize>) -> Result<Text>,
    ) -> Result<Text> {
        match view {
            Some(value) => present(value, &app.locale, Some(width)),
            None => Ok(Text::lines(&app.locale.t(placeholder))),
        }
    }

    let locale = &app.locale;
    match dialog {
        Dialog::Candidates => (
            locale.t(M::Candidates),
            resource(
                app,
                &app.candidateView,
                M::CandidateTerminalHelp,
                limit,
                views::candidates,
            ),
        ),
        Dialog::Research => (
            locale.t(M::ResearchTitle),
            resource(
                app,
                &app.researchView,
                M::ResearchTerminalHelp,
                limit,
                views::research,
            ),
        ),
        Dialog::Hooks => (
            locale.t(M::HookTitle),
            resource(app, &app.hooksView, M::HookPending, limit, views::hooks),
        ),
        Dialog::PermissionRules => (
            locale.t(M::PermissionRuleTitle),
            resource(
                app,
                &app.permissionRulesView,
                M::PermissionRulePending,
                limit,
                views::permissionRules,
            ),
        ),
        Dialog::Mcp => (
            locale.t(M::McpTitle),
            resource(app, &app.mcpView, M::McpTerminalHelp, limit, views::mcp),
        ),
        Dialog::ModelEditor => (
            locale.t(M::RecipeEditorTitle),
            resource(
                app,
                &app.modelEditorView,
                M::RecipeEditorHelp,
                limit,
                views::draft,
            ),
        ),
        Dialog::Gateway => (
            locale.t(M::GatewayTitle),
            resource(
                app,
                &app.gatewayView,
                M::GatewayTerminalHelp,
                limit,
                crate::Gateway::document,
            ),
        ),
        Dialog::Agents => (
            locale.t(M::Agents),
            resource(app, &app.agentView, M::AgentHelp, limit, views::agents),
        ),
        Dialog::Crons => (
            locale.t(M::Crons),
            resource(app, &app.cronView, M::Loading, limit, views::crons),
        ),
        _ => (
            locale.t(M::Composition),
            resource(
                app,
                &app.capabilities,
                M::Loading,
                limit,
                views::composition,
            ),
        ),
    }
}
/// The box of a dialog on `area`: as wide and high as its content asks,
/// within the screen less a margin, centred; the whole of a small screen.
fn dialogBox(area: Rect, wanted: (usize, usize)) -> Rect {
    let small = area.width < DIALOG_MARGIN_FROM.0 || area.height < DIALOG_MARGIN_FROM.1;
    let (mostWidth, mostHeight) = if small {
        (area.width, area.height)
    } else {
        (area.width - 4, area.height - 2)
    };
    // Two columns of border and two of padding; two rows of border.
    let width = (wanted.0.max(DIALOG_LEAST) + 4).min(mostWidth as usize) as u16;
    let height = (wanted.1 + 2).min(mostHeight as usize) as u16;
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}
fn dialog(frame: &mut Frame, app: &mut App, area: Rect) {
    if matches!(app.dialog, Dialog::Terminal) {
        // A terminal Job takes the screen it can get.
        let inset = if area.width > 30 && area.height > 12 {
            2
        } else {
            0
        };
        let rect = Rect::new(
            area.x + inset,
            area.y + inset,
            area.width.saturating_sub(inset * 2),
            area.height.saturating_sub(inset * 2),
        );
        frame.render_widget(Clear, rect);
        return super::TerminalView::draw(frame, app, rect);
    }
    let most = dialogBox(area, (usize::MAX / 2, 0)).width.saturating_sub(4) as usize;
    let (title, keys, body) = content(app, most);
    // A view that cannot be presented shows the fault that prevents it.
    let body = match body {
        Ok(body) => body,
        Err(error) => Body::plain(&app.faultText(&error)),
    };
    let keys = [dim(keys)];
    // A list keeps its columns; other text is wrapped at a readable width.
    let rowsWidth = match body.focus {
        Some(_) => body.rows.width(),
        None => body
            .rows
            .width()
            .min(PROSE_MOST)
            .max(body.rows.tableWidth()),
    };
    let wanted = body
        .head
        .width()
        .max(rowsWidth)
        .max(Present::width(&keys).min(72))
        .max(Present::width(&[plain(&title)]) + 4)
        .max(DIALOG_LEAST)
        .min(most.max(1));
    let keyRows = Present::wrap(&keys, wanted);
    let mut document = Document::default();
    let focus = body.focus;
    document.set(body.rows);
    document.reflow(wanted);
    // The head, the body, a blank row and the keys.
    let fixed = body.head.rows.len() + 1 + keyRows.len();
    let rect = dialogBox(area, (wanted, fixed + document.len().max(1)));
    frame.render_widget(Clear, rect);
    let block = panel(title).padding(Padding::horizontal(1));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    let [headArea, bodyArea, _, keyArea] = Layout::vertical([
        Constraint::Length(body.head.rows.len() as u16),
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(keyRows.len() as u16),
    ])
    .areas(inner);
    let height = bodyArea.height as usize;
    let last = document.len().saturating_sub(height);
    let offset = match focus {
        // The selected row stays in sight.
        Some(row) => (row + 1).saturating_sub(height).min(last),
        None => {
            app.dialogScroll = app.dialogScroll.min(last);
            app.dialogScroll
        }
    };
    frame.render_widget(
        Paragraph::new(
            body.head
                .rows
                .iter()
                .map(|row| line(row))
                .collect::<Vec<_>>(),
        ),
        headArea,
    );
    frame.render_widget(Paragraph::new(document.window(offset, height)), bodyArea);
    frame.render_widget(
        Paragraph::new(keyRows.iter().map(|row| line(row)).collect::<Vec<_>>()),
        keyArea,
    );
}
/// The text of a view the Host has answered with, or `placeholder` until it has.
fn viewText<V>(
    view: &Option<V>,
    placeholder: M<'_>,
    app: &App,
    format: impl Fn(&V, &crate::Locale) -> Result<String>,
) -> Result<String> {
    match view {
        Some(view) => format(view, &app.locale),
        None => Ok(app.locale.t(placeholder)),
    }
}
// The dialog that takes a Gateway secret.
fn gatewaySecretBody(app: &App) -> Body {
    let locale = &app.locale;
    let mut detail = Present::Detail::default();
    detail.push(
        locale.t(M::Expected),
        vec![shown(app.gatewaySecret.expected.to_string(), Role::Plain)],
    );
    detail.push(
        locale.t(M::GatewayOperation),
        vec![shown(&app.gatewaySecret.operation, Role::Plain)],
    );
    let mut rows = Text::default();
    paragraph(&mut rows, &locale.t(M::GatewaySecretHint), Role::Dim);
    rows.blank();
    rows.row(vec![shown(&app.gatewaySecret.reference, Role::Strong)]);
    rows.rows(detail.rows());
    rows.blank();
    rows.row(vec![span("••••••••", Role::Accent)]);
    Body {
        rows,
        ..Body::default()
    }
}
// The dialog that explains keys and commands.
fn helpBody(app: &App) -> Body {
    let locale = &app.locale;
    let mut rows = Text::default();
    rows.heading(locale.t(M::HelpKeys));
    paragraph(&mut rows, &locale.t(M::TuiHint), Role::Plain);
    let mut keys = Present::Detail::default();
    for (key, action) in app.keys.listed(locale) {
        keys.push(key, vec![plain(action)]);
    }
    rows.rows(keys.rows());
    rows.heading(locale.t(M::HelpWorkbench));
    paragraph(&mut rows, &locale.t(M::WorkbenchKeys), Role::Plain);
    rows.heading(locale.t(M::Commands));
    for commands in [
        M::TuiHelpCommands,
        M::InputCommands,
        M::CronCommands,
        M::WorktreeCommands,
    ] {
        paragraph(&mut rows, &locale.t(commands), Role::Plain);
    }
    Body {
        rows,
        ..Body::default()
    }
}
// The dialog that asks what became of a Run's calls of unknown outcome.
fn resolutionBody(app: &App) -> Result<Body> {
    let locale = &app.locale;
    let mut rows = Text::default();
    paragraph(&mut rows, &locale.t(M::RunResolveNote), Role::Plain);
    let calls = app
        .unresolvedRun()
        .and_then(|run| run["unresolved"].as_array())
        .into_iter()
        .flatten();
    for call in calls {
        rows.heading(
            app.tools
                .label(crate::Wire::text(&call["call"], "name")?, locale),
        );
        let shown = match crate::Effects::preview(&call["preview"], locale)? {
            Some(preview) => preview,
            None => crate::Wire::pretty(&call["call"]["arguments"]),
        };
        paragraph(&mut rows, &shown, Role::Plain);
    }
    Ok(Body {
        rows,
        ..Body::default()
    })
}
/// The dialog of a question or a plan.
fn dialogueBody(app: &App, dialogue: &super::Controller::Dialogue) -> Result<Body> {
    let locale = &app.locale;
    let mut rows = Text::default();
    if let Some(question) = dialogue.question() {
        let total = dialogue.questions().len();
        if total > 1 {
            rows.row(vec![dim(format!("{}/{total}", dialogue.index + 1))]);
        }
        paragraph(
            &mut rows,
            crate::Wire::text(question, "question")?,
            Role::Strong,
        );
        rows.blank();
        for (index, option) in question["options"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let mark = if dialogue.chosen.contains(&index) {
                "●"
            } else {
                " "
            };
            rows.row(vec![
                span(format!("{mark} {}. ", index + 1), Role::Accent),
                shown(crate::Wire::text(option, "label")?, Role::Plain),
            ]);
            if let Some(description) = option["description"].as_str() {
                paragraph(&mut rows, &format!("     {description}"), Role::Dim);
            }
        }
    } else {
        super::renderMarkdown(
            &mut rows,
            crate::Wire::text(&dialogue.approval["call"]["arguments"], "plan")?,
        );
    }
    rows.blank();
    rows.row(vec![
        dim(format!(
            "{} ",
            locale.t(if dialogue.question().is_some() {
                M::DialogueOther
            } else {
                M::PlanFeedback
            })
        )),
        shown(format!("{}▏", dialogue.text), Role::Plain),
    ]);
    Ok(Body {
        rows,
        ..Body::default()
    })
}
// The dialog that asks for a decision on an `ApprovalView`.
fn approvalBody(app: &App, approval: &serde_json::Value) -> Result<Body> {
    let locale = &app.locale;
    let mut rows = Text::default();
    let mut place = vec![shown(&app.host, Role::Dim)];
    // An approval is shown for the Session whose snapshot carries it.
    if let Some(snapshot) = app.snapshot() {
        place.push(shown(
            format!(" · {}", crate::Views::place(&snapshot["session"])?),
            Role::Dim,
        ));
    }
    rows.row(place);
    let scope = crate::Effects::workflowScope(approval, locale)?;
    if !scope.is_empty() {
        paragraph(&mut rows, &scope, Role::Plain);
    }
    if let Some(notice) = crate::Hooks::notice(approval, locale)? {
        paragraph(&mut rows, &notice, Role::Strong);
    }
    if let Some(reason) = approval["judgment"].as_str() {
        let judgment = locale.t(M::ApprovalJudgment { reason });
        paragraph(&mut rows, &judgment, Role::Strong);
    }
    let suggestions = crate::PermissionRules::suggestions(approval, locale)?;
    if !suggestions.is_empty() {
        rows.heading(locale.t(M::ApprovalSuggestedRules));
        for suggestion in suggestions {
            paragraph(&mut rows, &suggestion, Role::Plain);
        }
    }
    // The schema leaves an approval's preview optional.
    if let Some(preview) = crate::Effects::preview(&approval["preview"], locale)? {
        rows.blank();
        paragraph(&mut rows, &preview, Role::Plain);
    }
    rows.heading(locale.t(M::ToolArguments));
    paragraph(
        &mut rows,
        &crate::Wire::pretty(&approval["call"]),
        Role::Plain,
    );
    Ok(Body {
        rows,
        ..Body::default()
    })
}
// The worktree list: the workspace, then the table.
/// The settings dialog: the title with the model and the count of tuned
/// controls, then one row per setting with its value or 「默认」.
fn settingsDialog(app: &App, limit: usize) -> (String, String, Result<Body>) {
    use super::Controller::{SettingsRow, controlName, valueText};
    let locale = &app.locale;
    let model = app
        .snapshot()
        .and_then(|snapshot| snapshot["configSnapshot"]["binding"]["id"].as_str())
        .unwrap_or_default()
        .to_owned();
    let settings = app.sessionSettings();
    let tuned = settings
        .as_ref()
        .map_or(0, |settings| settings.controls.len());
    let mut title = format!("{} · {model}", locale.t(M::SessionSettings));
    if tuned > 0 {
        title = format!(
            "{title} · {}",
            locale.t(M::SettingsTunedCount {
                count: tuned as u64
            })
        );
    }
    let keys = locale.t(M::TuiSettingsKeys);
    let mut body = Body::default();
    let (Some(settings), true) = (settings, app.settingsView.is_some()) else {
        body.rows.row(vec![dim(locale.t(M::Loading))]);
        return (title, keys, Ok(body));
    };
    let fallback = locale.t(M::SettingsControlDefault);
    let rows: Vec<(String, String)> = app
        .settingsRows()
        .into_iter()
        .map(|row| match row {
            SettingsRow::Instructions => (
                locale.t(M::SettingsInstructions),
                match &settings.instructions {
                    Some(text) => {
                        let line = text.lines().next().unwrap_or_default().to_owned();
                        if settings.instructionsMode == "replace" {
                            format!("{line} · {}", locale.t(M::SettingsInstructionsReplace))
                        } else {
                            line
                        }
                    }
                    None => fallback.clone(),
                },
            ),
            SettingsRow::IdleCompaction => (
                locale.t(M::SettingsSessionIdle),
                locale.t(match settings.idleCompaction {
                    None => M::SettingsIdleFollow,
                    Some(true) => M::SettingsIdleOn,
                    Some(false) => M::SettingsIdleOff,
                }),
            ),
            SettingsRow::Control(name) => (
                controlName(locale, &name),
                settings
                    .controls
                    .get(&name)
                    .map_or_else(|| fallback.clone(), valueText),
            ),
        })
        .collect();
    let column = rows
        .iter()
        .map(|(label, _)| Present::width(&[plain(label)]))
        .max()
        .unwrap_or_default();
    for (index, (label, value)) in rows.iter().enumerate() {
        let chosen = index == app.selected;
        let padding = column - Present::width(&[plain(label)]) + 2;
        let role = if value == &fallback {
            Role::Dim
        } else if chosen {
            Role::Strong
        } else {
            Role::Plain
        };
        body.rows.row(Present::cut(
            &[
                if chosen {
                    span(SELECTED, Role::Accent)
                } else {
                    plain(UNSELECTED)
                },
                shown(
                    &format!("{label}{}", " ".repeat(padding)),
                    if chosen { Role::Strong } else { Role::Plain },
                ),
                shown(value, role),
            ],
            limit,
        ));
    }
    body.focus = Some(app.selected);
    (title, keys, Ok(body))
}
fn worktreesBody(app: &App, limit: usize) -> Body {
    let locale = &app.locale;
    let mut body = Body::list(
        &crate::Views::worktreeTable(locale, &app.worktrees),
        app.selected,
        limit,
        locale.t(M::WorktreeNone),
    );
    if let Some(workspace) = &app.worktreeWorkspace {
        body.head.rows.insert(0, vec![shown(workspace, Role::Dim)]);
    }
    body
}
// The dialog that asks before removal discards a worktree's work.
fn worktreeRemoveBody(app: &App, view: &ArmillaryProtocol::WorktreeView) -> Body {
    let locale = &app.locale;
    let question = match &view.changes {
        Some(changes) => locale.t(M::WorktreeRemoveConfirm {
            name: &view.name,
            files: &changes.files.to_string(),
            commits: &changes.commits.to_string(),
        }),
        None => locale.t(M::WorktreeRemoveUnknownConfirm { name: &view.name }),
    };
    let mut rows = Text::default();
    paragraph(&mut rows, &question, Role::Plain);
    rows.row(vec![shown(&view.path, Role::Dim)]);
    Body {
        rows,
        ..Body::default()
    }
}
// The dialog that confirms closing the Session.
fn closeBody(app: &App) -> Body {
    let mut rows = Text::default();
    // The dialog opens only for a selected Session.
    if let Some(session) = &app.session {
        rows.row(vec![shown(session, Role::Strong)]);
    }
    Body {
        rows,
        ..Body::default()
    }
}
fn activityBody(app: &App) -> Result<Body> {
    let mut body = Body::plain(&viewText(
        &app.activity,
        M::Loading,
        app,
        crate::Activity::render,
    )?);
    // The dialog opens only with the step path it shows.
    if let Some(path) = &app.activityPath {
        body.head.row(vec![shown(path, Role::Dim)]);
    }
    Ok(body)
}
fn jobBody(app: &App) -> Result<Body> {
    let locale = &app.locale;
    let mut body = Body::plain(&viewText(
        &app.taskDetail,
        M::Loading,
        app,
        crate::Effects::job,
    )?);
    body.rows.heading(locale.t(M::JobOutput));
    paragraph(
        &mut body.rows,
        &crate::Effects::jobOutputText(
            &app.taskOutput.entries,
            app.taskOutput.complete,
            app.taskOutput.truncated,
            locale,
        ),
        Role::Plain,
    );
    Ok(body)
}

#[cfg(test)]
mod Tests {
    use super::*;
    use crate::{Ports::ClientPort, Terminal::Keys::Keys, Workbench::View};
    use ratatui::{Terminal, backend::TestBackend};
    #[tokio::test]
    async fn threeLanguagesNarrowResizingAndApprovalKeepTheEditorIntact() {
        let temp = tempfile::tempdir().unwrap();
        let token = temp.path().join("token");
        crate::Durable::ReplaceFile(&token, b"fixture").unwrap();
        for language in ["en", "zh-Hans", "la"] {
            let client = ClientPort::remote("http://127.0.0.1:1", &token)
                .await
                .unwrap();
            let mut app = App::newIn(
                client,
                language,
                "test",
                "remote:fixture",
                Keys::load(None).unwrap(),
                temp.path().join(language),
                None,
            )
            .unwrap();
            app.editor.insert("中文 e\u{301} 👨‍👩‍👧‍👦\nunsent");
            let before = app.editor.buffer.clone();
            app.session = Some("s".into());
            let snapshot = serde_json::json!({"session":{"id":"s","state":"active","recipe":{"id":"agent","revision":1},"workspaceId":"w","createdAt":"now","cursor":"1","lifetime":"persistent","activity":"idle"},"cursor":"1","messages":[],"runs":[],"approvals":[]});
            app.admit(snapshot, "s").unwrap();
            app.workbench.show(View::Session {
                session: "s".into(),
            });
            app.projectionMut("s")
                .unwrap()
                .transcript
                .set(Text::lines(&"A long model answer\n".repeat(200)));
            // A second pane shows the attention list beside the conversation.
            app.workbench
                .split(ratatui::layout::Direction::Horizontal, View::Attention);
            for (width, height) in [(100, 35), (30, 14), (8, 5), (120, 40)] {
                let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
                terminal.draw(|frame| draw(frame, &mut app)).unwrap();
                assert_eq!(app.editor.buffer, before);
                app.dialog = Dialog::Help;
                terminal.draw(|frame| draw(frame, &mut app)).unwrap();
                assert_eq!(app.editor.buffer, before);
                app.dialog = Dialog::Approval(
                    serde_json::json!({"id":"approval-exact","call":{"name":"Read","arguments":{"path":"value.txt"}}}),
                );
                terminal.draw(|frame| draw(frame, &mut app)).unwrap();
                assert_eq!(app.editor.buffer, before);
                app.dialog = Dialog::Candidates;
                app.candidateView = Some(
                    serde_json::json!({"selection":{"attemptId":"sampling:a:1","resultDigest":"a".repeat(64),"owner":{"kind":"run","sessionId":"s","runId":"r"},"policy":{"kind":"manual"}},"candidates":[{"id":"choice-1","blocks":[{"kind":"text","text":"中文 e\u{301} 👨‍👩‍👧‍👦 preview"}]}]}),
                );
                terminal.draw(|frame| draw(frame, &mut app)).unwrap();
                assert_eq!(app.editor.buffer, before);
                app.dialog = Dialog::None;
            }
        }
    }
    /// An interface on a remote Host that is never reached, with Session `s` selected.
    async fn fixture(
        language: &str,
        directory: &std::path::Path,
        messages: serde_json::Value,
    ) -> App {
        let token = directory.join(format!("token-{language}"));
        crate::Durable::ReplaceFile(&token, b"fixture").unwrap();
        let client = ClientPort::remote("http://127.0.0.1:1", &token)
            .await
            .unwrap();
        let mut app = App::newIn(
            client,
            language,
            "test",
            "http://127.0.0.1:1",
            Keys::load(None).unwrap(),
            directory.join(language),
            None,
        )
        .unwrap();
        app.session = Some("s".into());
        let snapshot = serde_json::json!({"session":sessionView("s", "active"),"cursor":"1","messages":messages,"runs":[],"approvals":[]});
        app.admit(snapshot, "s").unwrap();
        app.workbench.show(View::Session {
            session: "s".into(),
        });
        app
    }
    fn sessionView(id: &str, state: &str) -> serde_json::Value {
        serde_json::json!({"id":id,"state":state,"recipe":{"id":"agent","revision":1},"workspaceId":"work","createdAt":"2026-12-06T01:09:00.000Z","cursor":"1","lifetime":"persistent","activity":"idle"})
    }
    /// The screen as rows of text, as `draw` leaves it.
    fn screen(app: &mut App, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| draw(frame, app)).unwrap();
        let buffer = terminal.backend().buffer();
        buffer
            .content
            .chunks(width as usize)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect())
            .collect()
    }
    /// Text without the cells a wide character leaves behind it.
    fn squeezed(text: &str) -> String {
        text.chars().filter(|character| *character != ' ').collect()
    }
    #[tokio::test]
    async fn userGutterFollowsDisplayLinesAndLeavesOtherSpeakersDistinct() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = fixture(
            "zh-Hans",
            temp.path(),
            serde_json::json!([
                {"id":"input","role":"user","blocks":[{"kind":"text","text":"你好吗呀\n\nOK"}]},
                {"id":"reply","role":"assistant","blocks":[{"kind":"text","text":"Hi"}]},
                {"id":"automatic","role":"user","source":{"kind":"jobNotice","taskId":"job-1","nominalUnixMs":0},
                 "blocks":[{"kind":"text","text":"notice"}]},
                {"id":"tool-output","role":"tool","blocks":[{"kind":"text","text":"result"}]}
            ]),
        )
        .await;
        app.rebuild().unwrap();
        let transcript = &mut app.projectionMut("s").unwrap().transcript;
        for (width, userLines) in [
            (32, vec!["▏ 你好吗呀", "▏", "▏ OK"]),
            (6, vec!["▏ 你好", "▏ 吗呀", "▏", "▏ OK"]),
            (2, vec!["你", "好", "吗", "呀", "", "OK"]),
        ] {
            transcript.reflow(width);
            let lines: Vec<_> = transcript
                .window(0, transcript.len())
                .iter()
                .map(|line| line.to_string().trim_end().to_owned())
                .collect();
            assert_eq!(&lines[..userLines.len()], &userLines);
            assert!(
                lines[userLines.len()..]
                    .iter()
                    .all(|row| !row.starts_with('▏'))
            );
            if width == 32 {
                assert_eq!(&lines[3..7], &["", "agent", "Hi", ""]);
                assert!(lines.iter().any(|row| row.contains("job-1")));
                assert!(lines.iter().any(|row| row == "notice"));
                assert!(lines.iter().any(|row| row == "result"));
            }
        }
    }
    #[tokio::test]
    async fn conversationShowsItsSpeakerAndKeepsMeasuredCountsInDetails() {
        let temp = tempfile::tempdir().unwrap();
        for (language, inputTitle) in [
            ("zh-Hans", "输入消息"),
            ("en", "Enter Message"),
            ("la", "Nuntium Scribe"),
        ] {
            let mut app = fixture(
                language,
                temp.path(),
                serde_json::json!([
                    {"id":"reply","role":"assistant","blocks":[{"kind":"text","text":"Salve!"}]}
                ]),
            )
            .await;
            let locale = crate::Locale::new(language);
            let projection = app.projectionMut("s").unwrap();
            let mut Snapshot = projection.State.Snapshot().clone();
            Snapshot["session"]["recipe"] =
                serde_json::json!({"id":"Aurora@Coding","revision":3});
            Snapshot["contextMeasurement"] = serde_json::json!({
                "requestId":"r","binding":{"id":"b","revision":1},"source":"utf8Estimate",
                "inputTokens":5949,"reservedOutputTokens":4096,"effectiveContextTokens":131072,
                "configuredContextTokens":131072,"remainingInputTokens":121027,"fits":true
            });
            projection.State.ReplaceSnapshot(Snapshot).unwrap();
            projection.invalidate();
            app.rebuild().unwrap();
            let rows = screen(&mut app, 132, 32);
            assert!(
                rows.iter()
                    .any(|row| squeezed(row).contains(&squeezed(&format!("{inputTitle} · s"))))
            );
            assert!(
                rows.iter().any(|row| row.contains("Aurora@Coding")),
                "{rows:?}"
            );
            assert!(rows.iter().all(|row| !row.contains("Aurora@Coding@")));
            assert!(rows.iter().any(|row| row.contains("Salve!")));
            assert!(!rows.iter().any(|row| row.contains("121027")));
            app.dialog = Dialog::Context;
            let details = squeezed(&screen(&mut app, 132, 32).join("\n"));
            for count in ["5949", "4096", "131072", "121027"] {
                assert!(details.contains(count));
            }
            assert!(details.contains(&squeezed(&locale.t(M::ContextSourceEstimate))));
            app.dialog = Dialog::None;
            let projection = app.projectionMut("s").unwrap();
            let mut Snapshot = projection.State.Snapshot().clone();
            Snapshot["contextMeasurement"]["fits"] = serde_json::json!(false);
            projection.State.ReplaceSnapshot(Snapshot).unwrap();
            projection.invalidate();
            app.rebuild().unwrap();
            let warning = squeezed(&locale.t(M::ContextBlocked));
            assert!(
                screen(&mut app, 132, 32)
                    .iter()
                    .any(|row| squeezed(row).contains(&warning))
            );
        }
    }
    #[tokio::test]
    async fn themePreviewStylesTheWholeFrameAndReopeningLoadsTheSavedChoice() {
        use crate::Present::Depth;
        use crate::Terminal::Theme::Theme;
        let temp = tempfile::tempdir().unwrap();
        let mut app = fixture("en", temp.path(), serde_json::json!([])).await;
        for depth in [Depth::Full, Depth::Indexed] {
            app.depth = depth;
            for (index, theme) in Theme::ALL.iter().enumerate() {
                app.dialog = Dialog::Theme(index);
                let mut terminal = Terminal::new(TestBackend::new(110, 30)).unwrap();
                terminal.draw(|frame| draw(frame, &mut app)).unwrap();
                let buffer = terminal.backend().buffer();
                let palette = theme.palette(depth);
                assert_eq!(buffer[(0, 0)].fg, palette.accent);
                assert_eq!(buffer[(0, 0)].bg, palette.background);
                assert_eq!(buffer[(0, 29)].bg, palette.background);
                assert_eq!(app.theme, Theme::Terminal);
            }
        }
        Theme::Nord.save(&temp.path().join("en")).unwrap();
        drop(app);
        let app = fixture("en", temp.path(), serde_json::json!([])).await;
        assert_eq!(app.theme, Theme::Nord);
    }
    #[tokio::test]
    async fn userBackgroundReachesBothEdgesAndStopsAtTheSeparator() {
        use crate::Terminal::Theme::Theme;
        let temp = tempfile::tempdir().unwrap();
        let mut app = fixture(
            "en",
            temp.path(),
            serde_json::json!([
                {"id":"u","role":"user","blocks":[{"kind":"text","text":"first\n\nlast"}]},
                {"id":"a","role":"assistant","blocks":[{"kind":"text","text":"reply"}]}
            ]),
        )
        .await;
        app.rebuild().unwrap();
        for depth in [crate::Present::Depth::Full, crate::Present::Depth::Indexed] {
            app.depth = depth;
            for theme in Theme::ALL {
                app.theme = theme;
                let colors = theme.palette(depth);
                let mut terminal = Terminal::new(TestBackend::new(80, 30)).unwrap();
                terminal.draw(|frame| draw(frame, &mut app)).unwrap();
                let buffer = terminal.backend().buffer();
                let row = (0..30).find(|y| buffer[(1, *y)].symbol() == "▏").unwrap();
                assert_ne!(colors.userBackground, colors.background);
                for y in row..row + 3 {
                    for x in 1..79 {
                        assert_eq!(buffer[(x, y)].bg, colors.userBackground);
                    }
                }
                for y in row + 3..row + 6 {
                    assert_eq!(buffer[(1, y)].bg, colors.background);
                }
            }
        }
    }
    #[tokio::test]
    async fn idleConversationUsesTheNoticeRowUntilFeedbackIsNeeded() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = fixture("en", temp.path(), serde_json::json!([])).await;
        let idle = screen(&mut app, 110, 30);
        let input = idle
            .iter()
            .position(|row| row.contains("Enter Message"))
            .unwrap();
        assert!(idle[input - 1].contains('└'));
        assert_eq!(idle.join("\n").matches("Ready").count(), 1);

        app.notice = "Message delivery failed".into();
        let warning = screen(&mut app, 110, 30);
        assert!(warning[input - 1].contains("Message delivery failed"));
        assert!(warning[input - 2].contains('└'));
        app.pending = true;
        let pending = screen(&mut app, 110, 30);
        assert!(pending[input - 1].contains(&app.locale.t(M::SubmissionUncertain)));
    }
    #[tokio::test]
    async fn theHeaderIsOneLineAndADialogIsSizedWithItsKeysInItsLastRow() {
        let temp = tempfile::tempdir().unwrap();
        for language in ["en", "zh-Hans", "la"] {
            let mut app = fixture(language, temp.path(), serde_json::json!([])).await;
            let locale = crate::Locale::new(language);
            let rows = screen(&mut app, 100, 30);
            let first = squeezed(&rows[0]);
            assert!(first.starts_with("✦ArmillaryCLI"), "{first}");
            assert!(first.contains(&squeezed(&locale.t(M::TuiIdle))) && first.contains("work"));
            let host = locale.t(M::HostRemote {
                server: "http://127.0.0.1:1",
            });
            assert!(first.ends_with(&squeezed(&host)), "{first}");
            // The panes start on the second line.
            assert!(rows[1].starts_with('◆'), "{}", rows[1]);
            // A narrow line gives up the Host and keeps the state.
            let narrow = squeezed(&screen(&mut app, 44, 20)[0]);
            assert!(narrow.contains("work") && !narrow.contains("127.0.0.1"));

            app.dialog = Dialog::Close;
            let rows = screen(&mut app, 100, 30);
            let title = squeezed(&locale.t(M::Close));
            let top = rows
                .iter()
                .position(|row| row.contains('┌') && squeezed(row).contains(&title))
                .unwrap();
            let bottom = (top..rows.len())
                .find(|index| rows[*index].contains('└') && !rows[*index].starts_with('└'))
                .unwrap();
            // Smaller than the screen, and the keys are the last inner row.
            assert!(bottom - top < 8, "{rows:#?}");
            assert!(rows[top].find('┌').unwrap() > 10);
            assert!(squeezed(&rows[bottom - 1]).contains(&squeezed(&locale.t(M::TuiCloseKeys))));
            assert!(rows[top + 1].contains('s'));
            // A screen without room for a margin gives a long dialog all of it.
            app.dialog = Dialog::Help;
            let small = screen(&mut app, 40, 12);
            assert!(
                small[0].starts_with('┌') && small[11].starts_with('└'),
                "{small:#?}"
            );
            app.dialog = Dialog::None;
        }
    }
    #[tokio::test]
    async fn theSessionListIsTheCommandLineTableWithOneSelectionMarkAndHelpListsEveryKey() {
        let temp = tempfile::tempdir().unwrap();
        for language in ["en", "zh-Hans", "la"] {
            let mut app = fixture(language, temp.path(), serde_json::json!([])).await;
            let locale = crate::Locale::new(language);
            app.sessions = [
                "7c3576dc-4aec-48f1-8926-69c8a2021c88",
                "140d76f7-7ba5-4170-91a1-92c8d51c16c2",
            ]
            .into_iter()
            .zip(["active", "closed"])
            .map(|(id, state)| crate::Terminal::Controller::SessionRow {
                id: id.into(),
                view: sessionView(id, state),
            })
            .collect();
            app.selected = 1;
            app.dialog = Dialog::Sessions;
            let rows = screen(&mut app, 110, 30);
            let header = rows
                .iter()
                .position(|row| squeezed(row).contains(&squeezed(&locale.t(M::ColumnWorkspace))))
                .unwrap();
            let (first, second) = (&rows[header + 1], &rows[header + 2]);
            assert!(
                first.contains("7c3576dc") && second.contains("140d76f7"),
                "{rows:#?}"
            );
            assert!(!first.contains('›') && second.contains('›'));
            // The state column starts at the same place in both rows.
            let column = |row: &str, mark| row.chars().position(|character| character == mark);
            assert_eq!(column(first, '●'), column(second, '○'));
            assert!(squeezed(&rows.join("")).contains(&squeezed(&locale.t(M::TuiSessionKeys))));

            // On a narrow screen a row is cut, not wrapped.
            let narrow = screen(&mut app, 60, 24);
            let marked = narrow.iter().position(|row| row.contains('›')).unwrap();
            assert!(narrow[marked].contains("140d76f7") && narrow[marked].contains('…'));
            assert!(narrow[marked - 1].contains("7c3576dc"), "{narrow:#?}");

            app.dialog = Dialog::Help;
            let help = squeezed(&screen(&mut app, 120, 70).join(""));
            for heading in [M::HelpKeys, M::HelpWorkbench, M::Commands] {
                assert!(help.contains(&squeezed(&locale.t(heading))));
            }
            for (key, action) in app.keys.listed(&locale) {
                assert!(
                    help.contains(&squeezed(&format!("{key}  {action}"))),
                    "{key} {action}"
                );
            }
        }
    }
    #[tokio::test]
    async fn theTranscriptShowsToolWorkAsRowsWithoutTheBlockJson() {
        let temp = tempfile::tempdir().unwrap();
        let messages = serde_json::json!([
            {"id":"m1","role":"user","blocks":[{"kind":"text","text":"read it"}]},
            {"id":"m2","role":"assistant","blocks":[{"kind":"toolCall","toolCall":{"id":"call-1","name":"Read","arguments":{"path":"value.txt"}}}]},
            {"id":"m3","role":"tool","blocks":[{"kind":"toolResult","toolResult":{"callId":"call-1","name":"Read","content":{"text":"fixture \u{1b}[2J text","truncated":false},"isError":false,"artifacts":[]}}]},
            {"id":"m4","role":"tool","blocks":[{"kind":"toolResult","toolResult":{"callId":"call-2","name":"Exec","content":"exit 2","isError":true,"artifacts":[]}}]},
        ]);
        let mut app = fixture("en", temp.path(), messages).await;
        app.rebuild().unwrap();
        let rows = screen(&mut app, 100, 40);
        let text = rows.join("\n");
        assert!(text.contains("✓ Read value.txt"), "{text}");
        assert!(text.contains("✗ Exec") && text.contains("exit 2"));
        assert!(!text.contains("fixture"));
        // The details show the content.
        app.details = true;
        app.invalidate();
        app.rebuild().unwrap();
        let text = screen(&mut app, 100, 40).join("\n");
        assert!(text.contains("truncated  false"));
        // The escape character does not reach the screen, and the block's own fields are not shown.
        assert!(!text.contains('\u{1b}') && text.contains("[2J text"));
        assert!(!text.contains("callId") && !text.contains("\"kind\""));
    }
}
