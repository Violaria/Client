use super::{
    Controller::{App, Dialog},
    Editor::{Position, Rows, Visible},
    Style::{Line, Paragraph, Shown, Style},
};
use crate::{
    Messages::Message as M,
    Present::{self, Dim, Plain, Role, Row, Span, Table, Text},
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
    Text: Text,
    UserRows: BTreeSet<usize>,
    Width: usize,
    Lines: Vec<(Row, bool)>,
    Dirty: bool,
}
impl Document {
    pub fn Set(&mut self, Text: Text) {
        self.SetTranscript(Text, BTreeSet::new());
    }
    pub(super) fn SetTranscript(&mut self, Text: Text, UserRows: BTreeSet<usize>) {
        if self.Text != Text || self.UserRows != UserRows {
            self.Text = Text;
            self.UserRows = UserRows;
            self.Dirty = true;
        }
    }
    /// Lays the rows out for `width` and returns how many lines were added
    /// at an unchanged width.
    pub fn Reflow(&mut self, Width: usize) -> isize {
        let Width = Width.max(1);
        let SameWidth = Width == self.Width;
        let Before = self.Lines.len();
        if !SameWidth || self.Dirty {
            self.Lines.clear();
            for Index in 0..self.Text.Rows.len() {
                let User = self.UserRows.contains(&Index);
                // Leave room for a full-width character beside the two-column gutter.
                let Gutter = User && Width >= 4;
                let Columns = if Gutter { Width - 2 } else { Width };
                for mut Row in self.Text.ReflowRow(Index, Columns) {
                    if Gutter {
                        Row.insert(0, Dim("▏ "));
                    }
                    self.Lines.push((Row, User));
                }
            }
            self.Width = Width;
            self.Dirty = false;
        }
        if SameWidth {
            self.Lines.len() as isize - Before as isize
        } else {
            0
        }
    }
    pub fn Len(&self) -> usize {
        self.Lines.len()
    }
    pub fn IsEmpty(&self) -> bool {
        self.Text.Rows.is_empty()
    }
    pub fn Window(&self, Offset: usize, Height: usize) -> Vec<Line<'static>> {
        self.Lines
            .iter()
            .skip(Offset)
            .take(Height)
            .map(|(Row, User)| {
                if *User {
                    super::Style::UserLine(Row, self.Width)
                } else {
                    Line(Row)
                }
            })
            .collect()
    }
}
/// A screen narrower or lower than this gives a dialog all of it.
const DialogMarginFrom: (u16, u16) = (50, 14);
/// The inner width a dialog has at least, when the screen allows it.
const DialogLeast: usize = 40;
/// The widest a dialog's running text is laid out.
const ProseMost: usize = 88;
/// The mark of the selected row of a list, and the room it takes.
const SelectedMark: &str = "› ";
const Unselected: &str = "  ";

/// A bordered box: accent when it has the focus, dim otherwise.
pub(super) fn Frame(Title: String, Focused: bool) -> Block<'static> {
    let Look = Style(if Focused { Role::Accent } else { Role::Dim });
    Block::default()
        .style(Style(Role::Plain))
        .title(Line::styled(
            format!(" {Title} "),
            Look.add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_style(Look)
}
/// A bordered box whose title has spans of its own, as `Frame` draws it.
pub(super) fn FrameWith(Title: Vec<ratatui::text::Span<'static>>, Focused: bool) -> Block<'static> {
    let Look = Style(if Focused { Role::Accent } else { Role::Dim });
    let mut Spans = vec![ratatui::text::Span::styled(" ", Look)];
    Spans.extend(Title);
    Spans.push(ratatui::text::Span::styled(" ", Look));
    Block::default()
        .style(Style(Role::Plain))
        .title(Line::from(Spans))
        .borders(Borders::ALL)
        .border_style(Look)
}
pub(super) fn Panel(Title: String) -> Block<'static> {
    Frame(Title, true)
}
pub(super) fn Safe(Value: impl AsRef<str>) -> String {
    Visible(Value.as_ref())
}
/// The first screen line: the product, the state of the active Run, the
/// workspace and worktree of the selected Session, and the Host at the end.
fn Header(App: &App, Width: usize) -> Line<'static> {
    let Locale = &App.Locale;
    let Active = App.ActiveRun();
    let Glyph = if Active.is_some() {
        ["✦", "☾", "✦", "☽"][(App.Tick / 3 % 4) as usize]
    } else {
        "✦"
    };
    let mut Row = vec![
        Span(format!("{Glyph} Armillary CLI"), Role::Accent),
        Plain("  "),
    ];
    // A Session without an active Run is idle.
    match Active.and_then(|Run| Run["State"].as_str()) {
        Some(Code) => Row.extend(Present::State(Locale, Code)),
        None => Row.push(Dim(Locale.T(M::TuiIdle))),
    }
    // No snapshot is loaded until a Session is selected.
    if let Some(Session) = App.Snapshot().map(|Snapshot| &Snapshot["Session"]) {
        if let Some(Name) = Session["Name"].as_str() {
            Row.extend([Dim(" · "), Shown(Name, Role::Strong)]);
        }
        if let Ok(Place) = crate::Views::Place(Session) {
            Row.extend([Dim(" · "), Shown(Place, Role::Plain)]);
        }
        if App.FolderOffline(Session) {
            Row.extend([Dim(" · "), Span(Locale.T(M::DeviceOffline), Role::Warn)]);
        }
        if let Some(Worktree) = Session.get("Worktree") {
            Row.extend([
                Dim(" · "),
                Shown(crate::Wire::OptionalText(Worktree, "Name"), Role::Plain),
                Shown(
                    format!(" · {}", crate::Wire::OptionalText(Worktree, "Branch")),
                    Role::Dim,
                ),
            ]);
        }
    }
    // Tuned controls mark the Session; their values are in the settings dialog.
    let Tuned = App
        .Snapshot()
        .and_then(|Snapshot| Snapshot["Settings"]["Controls"].as_object())
        .map_or(0, |Controls| Controls.len());
    if Tuned > 0 {
        Row.extend([
            Dim(" · "),
            Span(
                Locale.T(M::SettingsTunedCount {
                    Count: Tuned as u64,
                }),
                Role::Accent,
            ),
        ]);
    }
    if App
        .Snapshot()
        .is_some_and(|Snapshot| Snapshot["Session"]["Anonymous"] == true)
    {
        Row.extend([Dim(" · "), Span(Locale.T(M::AnonymousSession), Role::Warn)]);
    }
    let Mode = match App.ApprovalMode() {
        ApprovalMode::Ask => None,
        ApprovalMode::Auto => Some((M::ApprovalModeAuto, Role::Warn)),
        ApprovalMode::ApproveAll => Some((M::ApprovalModeApproveAll, Role::Warn)),
        ApprovalMode::Plan => Some((M::ApprovalModePlan, Role::Accent)),
    };
    if let Some((Name, Role)) = Mode {
        Row.extend([Dim(" · "), Span(Locale.T(Name), Role)]);
    }
    let Host = crate::App::HostLabel(Locale, &App.Host);
    let Host = Shown(Host, Role::Dim);
    let Taken = Present::Width(&Row) + Present::Width(std::slice::from_ref(&Host));
    // The Host is the first thing a narrow line gives up.
    if Taken + 2 <= Width {
        Row.extend([Plain(" ".repeat(Width - Taken)), Host]);
    }
    Line(&Row)
}
/// The line under the panes: what asks for an action, else the last notice.
fn Status(App: &App) -> Option<Line<'static>> {
    let Locale = &App.Locale;
    let Notice = if App.Pending && !App.Submitting {
        Span(Locale.T(M::SubmissionUncertain), Role::Warn)
    } else if !App.Notice.is_empty() {
        Shown(&App.Notice, Role::Plain)
    } else {
        return None;
    };
    Some(Line(&[Notice]))
}
/// An amount of money with its currency, to the cent.
pub(super) fn Money(Amount: f64, Currency: &str) -> String {
    format!("{Amount:.2} {Currency}")
}
/// The last line without a status line command: the selected Session's model
/// and context share, today's gateway cost and the budget left this month,
/// then the key hint at the right where it fits.
fn BuiltInStatus(App: &App, Width: usize) -> Line<'static> {
    let Locale = &App.Locale;
    let mut Items: Vec<Vec<Span>> = Vec::new();
    if let Some(Snapshot) = App.Snapshot() {
        let Measured = &Snapshot["ContextMeasurement"];
        let Model = Measured["Binding"]["Id"]
            .as_str()
            .or_else(|| Snapshot["Session"]["Model"].as_str());
        if let Some(Model) = Model {
            Items.push(vec![Shown(Model, Role::Plain)]);
        }
        if let (Some(Input), Some(Window)) = (
            Measured["InputTokens"].as_u64(),
            Measured["EffectiveContextTokens"]
                .as_u64()
                .filter(|Window| *Window > 0),
        ) {
            let Percent = Input * 100 / Window;
            let Role = if Measured["Fits"] == false {
                Role::Bad
            } else if Percent >= 80 {
                Role::Warn
            } else {
                Role::Dim
            };
            Items.push(vec![Span(
                Locale.T(M::StatusContext {
                    Percent: &Percent.to_string(),
                }),
                Role,
            )]);
        }
    }
    if let Some(Ok(Today)) = &App.Readings.Today {
        let Spent: Vec<String> = Today
            .Costs
            .iter()
            .map(|(Currency, Amount)| Money(*Amount, Currency))
            .collect();
        if !Spent.is_empty() {
            Items.push(vec![Dim(Locale.T(M::StatusToday {
                Amount: &Spent.join(" + "),
            }))]);
        }
    }
    if let Some(Ok(Budgets)) = &App.Readings.Budgets
        && let Some(Budget) = Budgets.first()
    {
        let Left = Budget.Remaining / Budget.Amount.max(f64::MIN_POSITIVE);
        let Role = if Left < 0.1 { Role::Warn } else { Role::Dim };
        Items.push(vec![Span(
            Locale.T(M::StatusBudget {
                Amount: &Money(Budget.Remaining, &Budget.Currency),
            }),
            Role,
        )]);
    }
    let mut Row = Vec::new();
    for (Index, Item) in Items.into_iter().enumerate() {
        if Index > 0 {
            Row.push(Dim(" · "));
        }
        Row.extend(Item);
    }
    let Hint = Dim(Locale.T(M::TuiHint));
    let Taken = Present::Width(&Row);
    let HintWidth = Present::Width(std::slice::from_ref(&Hint));
    if Row.is_empty() {
        Row.push(Hint);
    } else if Taken + HintWidth + 2 <= Width {
        Row.push(Plain(" ".repeat(Width - Taken - HintWidth)));
        Row.push(Hint);
    }
    Line(&Present::Cut(&Row, Width))
}
pub(crate) fn Draw(Frame: &mut Frame, App: &mut App) {
    let Theme = match App.Dialog {
        Dialog::Theme(Index) => super::Theme::Theme::All[Index],
        _ => App.Theme,
    };
    // The choice under the cursor is shown before it is taken.
    let Kept = App.Depth;
    if let Dialog::ColorMode(Index) = App.Dialog {
        App.Depth = match super::Preferences::ColorModes[Index].1 {
            Some(Explicit) => Explicit,
            // Automatic colour mode follows terminal detection.
            None => crate::Present::Depth::Detected(),
        };
    }
    let Altitude = crate::Sky::Scene::SunAltitude((App.Clock)(), &App.Location);
    super::Style::WithPalette(Theme.PaletteAt(App.Depth, Altitude), || {
        DrawWorkbench(Frame, App)
    });
    App.Depth = Kept;
}
fn DrawWorkbench(Frame: &mut Frame, App: &mut App) {
    Frame.render_widget(Block::default().style(Style(Role::Plain)), Frame.area());
    let Area = Frame.area();
    let Notice = Status(App);
    let Regions = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(u16::from(Notice.is_some())),
        Constraint::Length(6),
        Constraint::Length(1),
    ])
    .split(Area);
    Frame.render_widget(
        Paragraph::new(Header(App, Regions[0].width as usize)),
        Regions[0],
    );
    super::Panes::Draw(Frame, App, Regions[1]);
    if let Some(Notice) = Notice {
        Frame.render_widget(Paragraph::new(Notice), Regions[2]);
    }
    let Writing = matches!(App.Dialog, Dialog::None);
    let InputTitle = match &App.Session {
        Some(Id) => format!(
            "{} · {}",
            App.Locale.T(M::TuiMessageInput),
            crate::Present::ShortId(Id)
        ),
        None => App.Locale.T(M::TuiMessageInput),
    };
    let InputTitle = match &App.Vim {
        Some(Vim) if Vim.Normal => format!("{InputTitle} · {}", App.Locale.T(M::TuiVimNormal)),
        _ => InputTitle,
    };
    let mut Input = self::Frame(InputTitle, Writing).title_bottom(
        Line(&[Dim(format!(" {} ", App.Keys.Essentials(&App.Locale)))]).right_aligned(),
    );
    if let Some(Color) = App.Preferences.Color() {
        Input = Input.border_style(Style(Role::Plain).fg(Color));
    }
    let EditorArea = Input.inner(Regions[3]);
    Frame.render_widget(Input, Regions[3]);
    App.InputWidth = (EditorArea.width as usize).max(1);
    let Text = &App.Editor.Buffer.Text;
    let Lines = Rows(Text, App.InputWidth);
    let (Row, Column) = Position(Text, &Lines, App.Editor.Buffer.Cursor);
    let Start = Row.saturating_sub((EditorArea.height as usize).saturating_sub(1));
    let VisibleLines: Vec<Line<'static>> = Lines
        .iter()
        .skip(Start)
        .take(EditorArea.height as usize)
        .map(|Range| Line::from(Visible(&Text[Range.clone()])))
        .collect();
    Frame.render_widget(Paragraph::new(VisibleLines), EditorArea);
    if Writing && EditorArea.width > 0 && EditorArea.height > 0 {
        Frame.set_cursor_position((
            EditorArea.x + Column.min(EditorArea.width.saturating_sub(1) as usize) as u16,
            EditorArea.y + (Row - Start) as u16,
        ));
    }
    let Last = if App.Preferences.StatusLine.is_some() {
        Line(&[Shown(&App.StatusLine.Text, Role::Dim)])
    } else {
        BuiltInStatus(App, Regions[4].width as usize)
    };
    Frame.render_widget(Paragraph::new(Last), Regions[4]);
    if !Writing {
        Dialog(Frame, App, Area);
    } else if App.Suggesting() {
        let Choices = App.Choices();
        if Choices.is_empty() {
            return;
        }
        let Selected = App.MenuIndex(Choices.len());
        let Count = Choices
            .len()
            .min(5)
            .min(Regions[1].height.saturating_sub(2) as usize);
        if Count > 0 {
            let Rect = Rect::new(
                Area.x,
                Regions[1].bottom() - Count as u16 - 2,
                Area.width,
                Count as u16 + 2,
            );
            Frame.render_widget(Clear, Rect);
            let Rows = Choices
                .iter()
                .enumerate()
                .skip((Selected + 1).saturating_sub(Count))
                .take(Count)
                .map(|(I, C)| {
                    Line(&[
                        Plain(
                            if App.MenuSelection == Some(I)
                                || (App.Editor.Buffer.Text == "/" && I == Selected)
                            {
                                SelectedMark
                            } else {
                                Unselected
                            },
                        ),
                        Shown(&C.Command, Role::Accent),
                        Plain("  "),
                        Shown(&C.Label, Role::Plain),
                    ])
                })
                .collect::<Vec<_>>();
            Frame.render_widget(
                Paragraph::new(Rows).block(Panel(App.Locale.T(M::Commands))),
                Rect,
            );
        }
    }
}
/// What a dialog shows: rows that stay in place, rows that scroll, and the
/// scrolling row that must stay in sight.
#[derive(Default)]
struct Body {
    Head: Text,
    Rows: Text,
    Focus: Option<usize>,
}
impl Body {
    /// Text without layout of its own, one row per line.
    fn Plain(Text: &str) -> Self {
        let mut Rows = Text::default();
        Paragraph(&mut Rows, Text, Role::Plain);
        Self {
            Rows,
            ..Self::default()
        }
    }
    fn Structured(Rows: Text) -> Self {
        Self {
            Rows,
            ..Self::default()
        }
    }
    /// A table whose rows can be selected: the header stays in place and
    /// the selected row carries the mark and is bold.
    fn List(Table: &Table, Selected: usize, Limit: usize, Empty: String) -> Self {
        let mut Body = Self::default();
        if Table.Len() == 0 {
            Body.Rows.Row(vec![Dim(Empty)]);
            return Body;
        }
        let mut Rows = Table
            .Rows(Some(Limit.saturating_sub(SelectedMark.len())))
            .into_iter();
        // A row of a list stays one row: what does not fit is cut.
        if let Some(Header) = Rows.next() {
            let mut Row = vec![Plain(Unselected)];
            Row.extend(Header);
            Body.Head.Row(Present::Cut(&Row, Limit));
        }
        for (Index, Cells) in Rows.enumerate() {
            let Chosen = Index == Selected;
            let mut Row = vec![if Chosen {
                Span(SelectedMark, Role::Accent)
            } else {
                Plain(Unselected)
            }];
            Row.extend(Cells.into_iter().map(|mut Cell| {
                if Chosen && Cell.Role == Role::Plain {
                    Cell.Role = Role::Strong;
                }
                Cell
            }));
            Body.Rows.Row(Present::Cut(&Row, Limit));
        }
        Body.Focus = Some(Selected);
        Body
    }
}
/// The jump list: under a heading for each kind when everything is shown,
/// one row per entry with its mark, its name and what tells it apart.
fn JumpBody(App: &App, Limit: usize) -> Body {
    use super::Controller::{JumpEntry, JumpScope};
    let Locale = &App.Locale;
    let Entries = App.JumpEntries();
    let mut Body = Body::default();
    if Entries.is_empty() {
        let Empty = if App.JumpScope != JumpScope::All || !App.SessionQuery.is_empty() {
            M::ListEmpty
        } else {
            M::TuiEmptyHelp
        };
        Body.Rows.Row(vec![Dim(Locale.T(Empty))]);
        return Body;
    }
    let Grouped = App.JumpScope == JumpScope::All;
    let mut Kind = None;
    for (Index, Entry) in Entries.iter().enumerate() {
        if Grouped && Kind != Some(Entry.Kind()) {
            Kind = Some(Entry.Kind());
            if Index > 0 {
                Body.Rows.Blank();
            }
            Body.Rows.Row(vec![Span(
                Locale.T(M::JumpScope {
                    Scope: Entry.Kind().Code(),
                }),
                Role::Strong,
            )]);
        }
        let Chosen = Index == App.Selected;
        let mut Row = vec![if Chosen {
            Span(SelectedMark, Role::Accent)
        } else {
            Plain(Unselected)
        }];
        let Name = |Role: Role| {
            if Chosen && Role == Role::Plain {
                Role::Strong
            } else {
                Role
            }
        };
        let mut End = None;
        match Entry {
            JumpEntry::Session(Session) => {
                let State = App.SessionState(Session);
                Row.push(match super::Sidebar::MarkSpan(State) {
                    Some(Mark) => Mark,
                    None => Plain(" "),
                });
                Row.push(Plain(" "));
                let Recipe = Session.View["Recipe"]["Id"].as_str();
                let Title = match App.Titles.get(&Session.Id) {
                    Some(Title) => Safe(Title),
                    None => Present::ShortId(&Session.Id).to_owned(),
                };
                let Role = match App.RecipeColour(Recipe) {
                    Some(Colour) => Role::Colour(Colour),
                    None => Name(Role::Plain),
                };
                let Place = crate::Views::Place(&Session.View).ok();
                let Detail: Vec<String> = Recipe
                    .map(Safe)
                    .into_iter()
                    .chain(Place.map(Safe))
                    .collect();
                let Detail =
                    (!Detail.is_empty()).then(|| Dim(format!(" · {}", Detail.join(" · "))));
                End = Session.View["CreatedAt"]
                    .as_str()
                    .and_then(|Created| super::Panes::Age(Created, Locale));
                // A long title gives way to what tells the Session apart.
                let Room = Limit
                    .saturating_sub(Present::Width(&Row))
                    .saturating_sub(
                        Detail
                            .as_ref()
                            .map_or(0, |Detail| Present::Width(std::slice::from_ref(Detail))),
                    )
                    .saturating_sub(
                        End.as_ref()
                            .map_or(0, |End| Present::Width(&[Plain(End)]) + 2),
                    )
                    .max(16);
                Row.extend(Present::Cut(&[Span(Title, Role)], Room));
                Row.extend(Detail);
            }
            JumpEntry::Workspace(Place) => {
                Row.push(Plain("  "));
                Row.push(Span(
                    Safe(&Place.Name),
                    if Place.Online {
                        Name(Role::Plain)
                    } else {
                        Role::Dim
                    },
                ));
                let Device = match &Place.Device {
                    Some(Device) => Safe(Device),
                    None => Locale.T(M::HostWorkspace),
                };
                Row.push(Dim(format!(" · {Device}")));
                if !Place.Online {
                    Row.push(Dim(format!(" · {}", Locale.T(M::DeviceOffline))));
                }
            }
            JumpEntry::Recipe(Card) => {
                let Colour = Card.Color.as_deref().and_then(Present::HexColour);
                Row.push(match Colour {
                    Some(Colour) => Span("◆", Role::Colour(Colour)),
                    None => Dim("◆"),
                });
                Row.push(Plain(" "));
                Row.push(Span(
                    Safe(&Card.Selection.Id),
                    match Colour {
                        Some(Colour) => Role::Colour(Colour),
                        None => Name(Role::Plain),
                    },
                ));
                if let Some(Description) = &Card.Description {
                    Row.push(Dim(format!(" · {}", Safe(Description))));
                }
                End = Some(Locale.T(M::JumpNewSession));
            }
            JumpEntry::Command(Choice) => {
                Row.push(Plain("  "));
                Row.push(Span(Safe(&Choice.Command), Role::Accent));
                if !Choice.Label.is_empty() {
                    Row.push(Plain("  "));
                    Row.push(Span(Safe(&Choice.Label), Name(Role::Plain)));
                }
            }
        }
        // The end stands at the right while the row keeps room for its name.
        if let Some(End) = End {
            let (Taken, EndWidth) = (Present::Width(&Row), Present::Width(&[Plain(&End)]));
            if Taken + EndWidth + 2 <= Limit {
                Row.push(Plain(" ".repeat(Limit - Taken - EndWidth)));
                Row.push(Dim(End));
            }
        }
        if Chosen {
            Body.Focus = Some(Body.Rows.Rows.len());
        }
        Body.Rows.Row(Present::Cut(&Row, Limit));
    }
    Body
}
/// The title, the keys and the body of the open dialog.
fn Content(App: &App, Limit: usize) -> (String, String, Result<Body>) {
    let Locale = &App.Locale;
    let Keys = |Phrase: M<'_>| Locale.T(Phrase);
    let Scrolls = Keys(M::DialogKeys);
    match &App.Dialog {
        Dialog::None | Dialog::Terminal => (String::new(), String::new(), Ok(Body::default())),
        Dialog::CancelJob(Id) => (
            Locale.T(M::CancelJob),
            Keys(M::TuiConfirmKeys),
            Ok(Body::Plain(Id)),
        ),
        Dialog::Menu
        | Dialog::Theme(_)
        | Dialog::Language(_)
        | Dialog::ColorMode(_)
        | Dialog::DraftKinds
        | Dialog::DraftObjects
        | Dialog::NewRecipe
        | Dialog::NewWorkspace(_)
        | Dialog::Picker(_) => ChoiceDialog(App, Limit),
        Dialog::Phones(Panel) => (
            Locale.T(M::HandoffTitle),
            Keys(M::HandoffKeys),
            Ok(Body::Plain(&Panel.Text(Locale))),
        ),
        Dialog::Sessions => {
            use super::Controller::JumpScope;
            // The title tells what is shown and the words typed.
            let mut Title = vec![Locale.T(M::JumpTitle)];
            match App.JumpScope {
                JumpScope::All => {}
                JumpScope::Sessions(Some(Chosen)) => {
                    Title.push(Locale.State(super::Sidebar::StateCode(Chosen)))
                }
                Scope => Title.push(Locale.T(M::JumpScope {
                    Scope: Scope.Code(),
                })),
            }
            Title.extend((!App.SessionQuery.is_empty()).then(|| Safe(&App.SessionQuery)));
            (
                Title.join(" · "),
                Keys(M::TuiSessionKeys),
                Ok(JumpBody(App, Limit)),
            )
        }
        Dialog::Tasks => (
            Locale.T(M::Jobs),
            Keys(M::JobListKeys),
            crate::Views::JobTable(Locale, &App.TaskList)
                .map(|Table| Body::List(&Table, App.TaskSelected, Limit, Locale.T(M::JobEmpty))),
        ),
        Dialog::Job => (Locale.T(M::Job), Keys(M::JobDetailKeys), JobBody(App)),
        Dialog::Activity => (
            Locale.T(M::WorkflowActivity),
            Keys(M::ActivityKeys),
            ActivityBody(App),
        ),
        Dialog::GatewaySecret => (
            Locale.T(M::GatewaySecretSet),
            Keys(M::GatewaySecretKeys),
            Ok(GatewaySecretBody(App)),
        ),
        Dialog::Help => (Locale.T(M::Help), Scrolls, Ok(HelpBody(App))),
        Dialog::Approval(Approval) => (
            Locale.T(M::Approve),
            Keys(if Approval.get("SuggestedRules").is_some() {
                M::TuiApprovalRuleKeys
            } else {
                M::TuiApprovalKeys
            }),
            ApprovalBody(App, Approval),
        ),
        Dialog::Dialogue(Dialogue) => (
            Locale.T(if Dialogue.Question().is_some() {
                M::ToolAskUser
            } else {
                M::ToolExitPlan
            }),
            Keys(if Dialogue.Question().is_some() {
                M::TuiQuestionKeys
            } else {
                M::TuiPlanKeys
            }),
            DialogueBody(App, Dialogue),
        ),
        Dialog::Resolution => (
            Locale.T(M::RunResolve),
            Keys(M::TuiResolveKeys),
            ResolutionBody(App),
        ),
        Dialog::Close => (
            Locale.T(M::Close),
            Keys(M::TuiCloseKeys),
            Ok(CloseBody(App)),
        ),
        Dialog::Delete => (
            Locale.T(M::SessionDelete),
            Keys(
                if App.Snapshot().is_some_and(|Snapshot| {
                    !matches!(
                        Snapshot["Session"]["State"].as_str(),
                        Some("Closed" | "Closing")
                    )
                }) {
                    M::TuiDeleteOpenKeys
                } else {
                    M::TuiDeleteKeys
                },
            ),
            Ok(CloseBody(App)),
        ),
        Dialog::Worktrees => (
            Locale.T(M::Worktrees),
            Keys(M::WorktreeKeys),
            Ok(WorktreesBody(App, Limit)),
        ),
        Dialog::WorktreeRemove(View) => (
            Locale.T(M::WorktreeRemove),
            Keys(M::WorktreeConfirmKeys),
            Ok(WorktreeRemoveBody(App, View)),
        ),
        Dialog::Inputs => (
            Locale.T(M::Inputs),
            Keys(M::InputKeys),
            App.InputDocument().map(|Text| Body::Plain(&Text)),
        ),
        Dialog::Context => (
            Locale.T(M::TuiContextUsage),
            Scrolls,
            crate::Context::Details(
                match App.Snapshot() {
                    Some(Explicit) => Explicit,
                    // A view may render before the first snapshot arrives.
                    None => &serde_json::Value::Null,
                },
                Locale,
            )
            .map(|Text| Body::Plain(&Text)),
        ),
        Dialog::Page => match &App.Page {
            Some(Page) => {
                let mut Text = Page.Text.clone();
                if let Some(Start) = Page.Told {
                    // One more line every 300 ms.
                    Text.Rows
                        .truncate((App.Tick.wrapping_sub(Start) / 3) as usize + 1);
                }
                (Page.Title.clone(), Scrolls, Ok(Body::Structured(Text)))
            }
            None => (String::new(), Scrolls, Ok(Body::default())),
        },
        Dialog::Settings => SettingsDialog(App, Limit),
        Dialog::Skills => (
            Locale.T(M::SkillCommands),
            Scrolls,
            crate::Views::Resources::Skills(App.Snapshot(), Locale, Some(Limit))
                .map(Body::Structured),
        ),
        Module => {
            let (Title, Text) = ModuleText(App, Module, Limit);
            (
                Title,
                if matches!(Module, Dialog::ModelEditor) {
                    Keys(M::TuiDraftKeys)
                } else {
                    Scrolls
                },
                Text.map(Body::Structured),
            )
        }
    }
}
/// The title, the keys and the body of a dialog that lists choices.
fn ChoiceDialog(App: &App, Limit: usize) -> (String, String, Result<Body>) {
    let Locale = &App.Locale;
    let Keys = |Phrase: M<'_>| Locale.T(Phrase);
    let (Title, Choices, Selected) = match &App.Dialog {
        Dialog::Menu => {
            let Choices = App.Choices();
            let Selected = App.MenuIndex(Choices.len());
            (
                format!("{} · {}", Locale.T(M::Commands), Safe(&App.MenuQuery)),
                Choices
                    .into_iter()
                    .map(|C| format!("{}  {}", C.Label, C.Command))
                    .collect::<Vec<_>>(),
                Selected,
            )
        }
        Dialog::Theme(Index) => (
            Locale.T(M::TuiTheme),
            super::Theme::Theme::All
                .iter()
                .map(|Theme| Theme.Label(Locale))
                .collect(),
            *Index,
        ),
        Dialog::Language(Index) => (
            Locale.T(M::Language),
            crate::Registry::LanguageNames
                .iter()
                .map(|Name| (*Name).to_owned())
                .collect(),
            *Index,
        ),
        Dialog::ColorMode(Index) => (
            Locale.T(M::TuiColorMode),
            [
                M::TuiColorModeAuto,
                M::TuiColorModeFull,
                M::TuiColorModeIndexed,
            ]
            .map(|Mode| Locale.T(Mode))
            .into(),
            *Index,
        ),
        Dialog::DraftKinds => (
            Locale.T(M::RecipeEditorTitle),
            crate::ModelEditor::KindNameTable
                .iter()
                .map(|Kind| Kind.to_string())
                .chain(std::iter::once(Locale.T(M::RecipeEditorShow)))
                .collect(),
            App.Selected,
        ),
        Dialog::DraftObjects => (
            Locale.T(M::ConfigSelect),
            App.DraftObjects.iter().map(|R| R.Id.clone()).collect(),
            App.Selected,
        ),
        Dialog::Picker(Picker) => (
            Picker.Title.clone(),
            Picker.Rows.iter().map(|Row| Row.0.clone()).collect(),
            Picker.Index,
        ),
        Dialog::NewRecipe => (
            Locale.T(M::Recipe),
            App.CreationRecipes.iter().map(|R| R.Id.clone()).collect(),
            App.Selected,
        ),
        _ => (
            Locale.T(M::Workspace),
            App.CreationWorkspaces.clone(),
            App.Selected,
        ),
    };
    let mut Body = Body::default();
    let Faces = matches!(App.Dialog, Dialog::NewRecipe).then_some(&App.CreationFaces);
    for (I, Option) in Choices.iter().enumerate() {
        let mut Row = vec![Plain(if I == Selected {
            SelectedMark
        } else {
            Unselected
        })];
        let Face = Faces.and_then(|Faces| Faces.get(I));
        if let Some(Face) = Face {
            let Mark = Face
                .Color
                .as_deref()
                .and_then(Present::HexColour)
                .map_or(Role::Dim, Role::Colour);
            Row.push(Span("● ", Mark));
        }
        Row.push(Shown(Option, Role::Plain));
        if let Some(Description) = Face.and_then(|Face| Face.Description.as_deref()) {
            Row.push(Span(format!("  {Description}"), Role::Dim));
        }
        Body.Rows.Row(Present::Cut(&Row, Limit));
    }
    if Choices.is_empty() {
        Body.Rows.Row(vec![Dim(if App.Busy() {
            Locale.T(M::Loading)
        } else {
            Locale.T(M::TuiNoMatches)
        })]);
    }
    Body.Focus = Some(Selected);
    (
        Title,
        Keys(match App.Dialog {
            Dialog::Menu => M::TuiMenuKeys,
            Dialog::Theme(_) | Dialog::ColorMode(_) => M::TuiThemeKeys,
            Dialog::Picker(_) => M::TuiPickerKeys,
            _ => M::TuiSelectKeys,
        }),
        Ok(Body),
    )
}
/// Title and text of a dialog that shows a module's shared view.
fn ModuleText(App: &App, Dialog: &Dialog, Limit: usize) -> (String, Result<Text>) {
    use crate::Views::Resources as views;
    fn Resource<V>(
        App: &App,
        View: &Option<V>,
        Placeholder: M<'_>,
        Width: usize,
        Present: fn(&V, &crate::Locale, Option<usize>) -> Result<Text>,
    ) -> Result<Text> {
        match View {
            Some(Value) => Present(Value, &App.Locale, Some(Width)),
            None => Ok(Text::Lines(&App.Locale.T(Placeholder))),
        }
    }

    let Locale = &App.Locale;
    match Dialog {
        Dialog::Candidates => (
            Locale.T(M::Candidates),
            Resource(
                App,
                &App.CandidateView,
                M::CandidateTerminalHelp,
                Limit,
                views::Candidates,
            ),
        ),
        Dialog::Research => (
            Locale.T(M::ResearchTitle),
            Resource(
                App,
                &App.ResearchView,
                M::ResearchTerminalHelp,
                Limit,
                views::Research,
            ),
        ),
        Dialog::Hooks => (
            Locale.T(M::HookTitle),
            Resource(App, &App.HooksView, M::HookPending, Limit, views::Hooks),
        ),
        Dialog::PermissionRules => (
            Locale.T(M::PermissionRuleTitle),
            Resource(
                App,
                &App.PermissionRulesView,
                M::PermissionRulePending,
                Limit,
                views::PermissionRules,
            ),
        ),
        Dialog::Mcp => (
            Locale.T(M::McpTitle),
            Resource(App, &App.McpView, M::McpTerminalHelp, Limit, views::Mcp),
        ),
        Dialog::ModelEditor => (
            Locale.T(M::RecipeEditorTitle),
            Resource(
                App,
                &App.ModelEditorView,
                M::RecipeEditorHelp,
                Limit,
                views::Draft,
            ),
        ),
        Dialog::Gateway => (
            Locale.T(M::GatewayTitle),
            Resource(
                App,
                &App.GatewayView,
                M::GatewayTerminalHelp,
                Limit,
                crate::Gateway::Document,
            ),
        ),
        Dialog::Agents => (
            Locale.T(M::Agents),
            Resource(App, &App.AgentView, M::AgentHelp, Limit, views::Agents),
        ),
        Dialog::Crons => (
            Locale.T(M::Crons),
            Resource(App, &App.CronView, M::Loading, Limit, views::Crons),
        ),
        _ => (
            Locale.T(M::Composition),
            Resource(
                App,
                &App.Capabilities,
                M::Loading,
                Limit,
                views::Composition,
            ),
        ),
    }
}
/// The box of a dialog on `area`: as wide and high as its content asks,
/// within the screen less a margin, centred; the whole of a small screen.
fn DialogBox(Area: Rect, Wanted: (usize, usize)) -> Rect {
    let Small = Area.width < DialogMarginFrom.0 || Area.height < DialogMarginFrom.1;
    let (MostWidth, MostHeight) = if Small {
        (Area.width, Area.height)
    } else {
        (Area.width - 4, Area.height - 2)
    };
    // Two columns of border and two of padding; two rows of border.
    let Width = (Wanted.0.max(DialogLeast) + 4).min(MostWidth as usize) as u16;
    let Height = (Wanted.1 + 2).min(MostHeight as usize) as u16;
    Rect::new(
        Area.x + (Area.width - Width) / 2,
        Area.y + (Area.height - Height) / 2,
        Width,
        Height,
    )
}
fn Dialog(Frame: &mut Frame, App: &mut App, Area: Rect) {
    if matches!(App.Dialog, Dialog::Terminal) {
        // A terminal Job takes the screen it can get.
        let Inset = if Area.width > 30 && Area.height > 12 {
            2
        } else {
            0
        };
        let Rect = Rect::new(
            Area.x + Inset,
            Area.y + Inset,
            Area.width.saturating_sub(Inset * 2),
            Area.height.saturating_sub(Inset * 2),
        );
        Frame.render_widget(Clear, Rect);
        return super::TerminalView::Draw(Frame, App, Rect);
    }
    let Most = DialogBox(Area, (usize::MAX / 2, 0)).width.saturating_sub(4) as usize;
    if let Dialog::Phones(Panel) = &mut App.Dialog {
        Panel.Expire();
    }
    let (Title, Keys, Body) = Content(App, Most);
    // A view that cannot be presented shows the fault that prevents it.
    let Body = match Body {
        Ok(Body) => Body,
        Err(Error) => Body::Plain(&App.FaultText(&Error)),
    };
    let Keys = [Dim(Keys)];
    // A list keeps its columns; other text is wrapped at a readable width.
    let RowsWidth = match Body.Focus {
        Some(_) => Body.Rows.Width(),
        None => Body.Rows.Width().min(ProseMost).max(Body.Rows.TableWidth()),
    };
    let Wanted = Body
        .Head
        .Width()
        .max(RowsWidth)
        .max(Present::Width(&Keys).min(72))
        .max(Present::Width(&[Plain(&Title)]) + 4)
        .max(DialogLeast)
        .min(Most.max(1));
    let KeyRows = Present::Wrap(&Keys, Wanted);
    let mut Document = Document::default();
    let Focus = Body.Focus;
    Document.Set(Body.Rows);
    Document.Reflow(Wanted);
    // The head, the body, a blank row and the keys.
    let Fixed = Body.Head.Rows.len() + 1 + KeyRows.len();
    let Rect = DialogBox(Area, (Wanted, Fixed + Document.Len().max(1)));
    Frame.render_widget(Clear, Rect);
    let Block = Panel(Title).padding(Padding::horizontal(1));
    let Inner = Block.inner(Rect);
    Frame.render_widget(Block, Rect);
    let [HeadArea, BodyArea, _, KeyArea] = Layout::vertical([
        Constraint::Length(Body.Head.Rows.len() as u16),
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(KeyRows.len() as u16),
    ])
    .areas(Inner);
    let Height = BodyArea.height as usize;
    let Last = Document.Len().saturating_sub(Height);
    let Offset = match Focus {
        // The selected row stays in sight.
        Some(Row) => (Row + 1).saturating_sub(Height).min(Last),
        None => {
            App.DialogScroll = App.DialogScroll.min(Last);
            App.DialogScroll
        }
    };
    Frame.render_widget(
        Paragraph::new(
            Body.Head
                .Rows
                .iter()
                .map(|Row| Line(Row))
                .collect::<Vec<_>>(),
        ),
        HeadArea,
    );
    Frame.render_widget(Paragraph::new(Document.Window(Offset, Height)), BodyArea);
    Frame.render_widget(
        Paragraph::new(KeyRows.iter().map(|Row| Line(Row)).collect::<Vec<_>>()),
        KeyArea,
    );
}
/// The text of a view the Host has answered with, or `placeholder` until it has.
fn ViewText<V>(
    View: &Option<V>,
    Placeholder: M<'_>,
    App: &App,
    Format: impl Fn(&V, &crate::Locale) -> Result<String>,
) -> Result<String> {
    match View {
        Some(View) => Format(View, &App.Locale),
        None => Ok(App.Locale.T(Placeholder)),
    }
}
// The dialog that takes a Gateway secret.
fn GatewaySecretBody(App: &App) -> Body {
    let Locale = &App.Locale;
    let mut Detail = Present::Detail::default();
    Detail.Push(
        Locale.T(M::Expected),
        vec![Shown(App.GatewaySecret.Expected.to_string(), Role::Plain)],
    );
    Detail.Push(
        Locale.T(M::GatewayOperation),
        vec![Shown(&App.GatewaySecret.Operation, Role::Plain)],
    );
    let mut Rows = Text::default();
    Paragraph(&mut Rows, &Locale.T(M::GatewaySecretHint), Role::Dim);
    Rows.Blank();
    Rows.Row(vec![Shown(&App.GatewaySecret.Reference, Role::Strong)]);
    Rows.Rows(Detail.Rows());
    Rows.Blank();
    Rows.Row(vec![Span("••••••••", Role::Accent)]);
    Body {
        Rows,
        ..Body::default()
    }
}
// The dialog that explains keys and commands.
fn HelpBody(App: &App) -> Body {
    let Locale = &App.Locale;
    let mut Rows = Text::default();
    Rows.Heading(Locale.T(M::HelpKeys));
    Paragraph(&mut Rows, &Locale.T(M::TuiHint), Role::Plain);
    let mut Keys = Present::Detail::default();
    for (Key, Action) in App.Keys.Listed(Locale) {
        Keys.Push(Key, vec![Plain(Action)]);
    }
    Rows.Rows(Keys.Rows());
    Rows.Heading(Locale.T(M::HelpWorkbench));
    Paragraph(&mut Rows, &Locale.T(M::WorkbenchKeys), Role::Plain);
    Rows.Heading(Locale.T(M::Commands));
    for CommandRows in [
        M::TuiHelpCommands,
        M::TuiHelpEscape,
        M::InputCommands,
        M::CronCommands,
        M::WorktreeCommands,
    ] {
        Paragraph(&mut Rows, &Locale.T(CommandRows), Role::Plain);
    }
    Body {
        Rows,
        ..Body::default()
    }
}
// The dialog that asks what became of a Run's calls of unknown outcome.
fn ResolutionBody(App: &App) -> Result<Body> {
    let Locale = &App.Locale;
    let mut Rows = Text::default();
    Paragraph(&mut Rows, &Locale.T(M::RunResolveNote), Role::Plain);
    let Calls = App
        .UnresolvedRun()
        .and_then(|Run| Run["Unresolved"].as_array())
        .into_iter()
        .flatten();
    for Call in Calls {
        Rows.Heading(
            App.Tools
                .Label(crate::Wire::Text(&Call["Call"], "Name")?, Locale),
        );
        let Shown = match crate::Effects::Preview(&Call["Preview"], Locale)? {
            Some(Preview) => Preview,
            None => crate::Wire::Pretty(&Call["Call"]["Arguments"]),
        };
        Paragraph(&mut Rows, &Shown, Role::Plain);
    }
    Ok(Body {
        Rows,
        ..Body::default()
    })
}
/// The dialog of a question or a plan.
fn DialogueBody(App: &App, Dialogue: &super::Controller::Dialogue) -> Result<Body> {
    let Locale = &App.Locale;
    let mut Rows = Text::default();
    if let Some(Question) = Dialogue.Question() {
        let Total = Dialogue.Questions().len();
        if Total > 1 {
            Rows.Row(vec![Dim(format!("{}/{Total}", Dialogue.Index + 1))]);
        }
        Paragraph(&mut Rows, &Question.Question, Role::Strong);
        Rows.Blank();
        for (Index, Option) in Question.Options.iter().enumerate() {
            let Mark = if Dialogue.Chosen.contains(&Index) {
                "●"
            } else {
                " "
            };
            Rows.Row(vec![
                Span(format!("{Mark} {}. ", Index + 1), Role::Accent),
                Shown(&Option.Label, Role::Plain),
            ]);
            if let Some(Description) = Option.Description.as_deref() {
                Paragraph(&mut Rows, &format!("     {Description}"), Role::Dim);
            }
        }
    } else {
        super::RenderMarkdown(
            &mut Rows,
            Dialogue.Plan.as_deref().ok_or_else(|| {
                crate::Transport::Failure::New("Protocol.Invalid", "Missing plan")
            })?,
        );
    }
    Rows.Blank();
    Rows.Row(vec![
        Dim(format!(
            "{} ",
            Locale.T(if Dialogue.Question().is_some() {
                M::DialogueOther
            } else {
                M::PlanFeedback
            })
        )),
        Shown(format!("{}▏", Dialogue.Text), Role::Plain),
    ]);
    Ok(Body {
        Rows,
        ..Body::default()
    })
}
// The dialog that asks for a decision on an `ApprovalView`.
fn ApprovalBody(App: &App, Approval: &serde_json::Value) -> Result<Body> {
    let Locale = &App.Locale;
    let mut Rows = Text::default();
    let mut Place = vec![Shown(&App.Host, Role::Dim)];
    // An approval is shown for the Session whose snapshot carries it.
    if let Some(Snapshot) = App.Snapshot() {
        Place.push(Shown(
            format!(" · {}", crate::Views::Place(&Snapshot["Session"])?),
            Role::Dim,
        ));
    }
    Rows.Row(Place);
    let Scope = crate::Effects::WorkflowScope(Approval, Locale)?;
    if !Scope.is_empty() {
        Paragraph(&mut Rows, &Scope, Role::Plain);
    }
    if let Some(Notice) = crate::Hooks::Notice(Approval, Locale)? {
        Paragraph(&mut Rows, &Notice, Role::Strong);
    }
    if let Some(Reason) = Approval["Judgment"].as_str() {
        let Judgment = Locale.T(M::ApprovalJudgment { Reason });
        Paragraph(&mut Rows, &Judgment, Role::Strong);
    }
    let Suggestions = crate::PermissionRules::Suggestions(Approval, Locale)?;
    if !Suggestions.is_empty() {
        Rows.Heading(Locale.T(M::ApprovalSuggestedRules));
        for Suggestion in Suggestions {
            Paragraph(&mut Rows, &Suggestion, Role::Plain);
        }
    }
    // The schema leaves an approval's preview optional.
    if let Some(Preview) = crate::Effects::Preview(&Approval["Preview"], Locale)? {
        Rows.Blank();
        Paragraph(&mut Rows, &Preview, Role::Plain);
    }
    Rows.Heading(Locale.T(M::ToolArguments));
    Paragraph(
        &mut Rows,
        &crate::Wire::Pretty(&Approval["Call"]),
        Role::Plain,
    );
    Ok(Body {
        Rows,
        ..Body::default()
    })
}
// The worktree list: the workspace, then the table.
/// The settings dialog: the title with the model and the count of tuned
/// controls, then one row per setting with its value or 「默认」.
fn SettingsDialog(App: &App, Limit: usize) -> (String, String, Result<Body>) {
    use super::Controller::{ControlName, SettingsRow, ValueText};
    let Locale = &App.Locale;
    let Model = App
        .Snapshot()
        .and_then(|Snapshot| Snapshot["ConfigSnapshot"]["Binding"]["Id"].as_str())
        .unwrap_or_default()
        .to_owned();
    let Settings = App.SessionSettings();
    let Tuned = Settings
        .as_ref()
        .map_or(0, |Settings| Settings.Controls.len());
    let mut Title = format!("{} · {Model}", Locale.T(M::SessionSettings));
    if Tuned > 0 {
        Title = format!(
            "{Title} · {}",
            Locale.T(M::SettingsTunedCount {
                Count: Tuned as u64
            })
        );
    }
    let Keys = Locale.T(M::TuiSettingsKeys);
    let mut Body = Body::default();
    let (Some(Settings), true) = (Settings, App.SettingsView.is_some()) else {
        Body.Rows.Row(vec![Dim(Locale.T(M::Loading))]);
        return (Title, Keys, Ok(Body));
    };
    let Fallback = Locale.T(M::SettingsControlDefault);
    let Rows: Vec<(String, String)> = App
        .SettingsRows()
        .into_iter()
        .map(|Row| match Row {
            SettingsRow::Instructions => (
                Locale.T(M::SettingsInstructions),
                match &Settings.Instructions {
                    Some(Text) => {
                        let Line = Text.lines().next().unwrap_or_default().to_owned();
                        if Settings.InstructionsMode == "Replace" {
                            format!("{Line} · {}", Locale.T(M::SettingsInstructionsReplace))
                        } else {
                            Line
                        }
                    }
                    None => Fallback.clone(),
                },
            ),
            SettingsRow::IdleCompaction => (
                Locale.T(M::SettingsSessionIdle),
                Locale.T(match Settings.IdleCompaction {
                    None => M::SettingsIdleFollow,
                    Some(true) => M::SettingsIdleOn,
                    Some(false) => M::SettingsIdleOff,
                }),
            ),
            SettingsRow::Control(Name) => (
                ControlName(Locale, &Name),
                Settings
                    .Controls
                    .get(&Name)
                    .map_or_else(|| Fallback.clone(), ValueText),
            ),
        })
        .collect();
    let Column = Rows
        .iter()
        .map(|(Label, _)| Present::Width(&[Plain(Label)]))
        .fold(0, usize::max);
    for (Index, (Label, Value)) in Rows.iter().enumerate() {
        let Chosen = Index == App.Selected;
        let Padding = Column - Present::Width(&[Plain(Label)]) + 2;
        let Role = if Value == &Fallback {
            Role::Dim
        } else if Chosen {
            Role::Strong
        } else {
            Role::Plain
        };
        Body.Rows.Row(Present::Cut(
            &[
                if Chosen {
                    Span(SelectedMark, Role::Accent)
                } else {
                    Plain(Unselected)
                },
                Shown(
                    format!("{Label}{}", " ".repeat(Padding)),
                    if Chosen { Role::Strong } else { Role::Plain },
                ),
                Shown(Value, Role),
            ],
            Limit,
        ));
    }
    Body.Focus = Some(App.Selected);
    (Title, Keys, Ok(Body))
}
fn WorktreesBody(App: &App, Limit: usize) -> Body {
    let Locale = &App.Locale;
    let mut Body = Body::List(
        &crate::Views::WorktreeTable(Locale, &App.Worktrees),
        App.Selected,
        Limit,
        Locale.T(M::WorktreeNone),
    );
    if let Some(Workspace) = &App.WorktreeWorkspace {
        Body.Head.Rows.insert(0, vec![Shown(Workspace, Role::Dim)]);
    }
    Body
}
// The dialog that asks before removal discards a worktree's work.
fn WorktreeRemoveBody(App: &App, View: &ArmillaryProtocol::WorktreeView) -> Body {
    let Locale = &App.Locale;
    let Question = match &View.Changes {
        Some(Changes) => Locale.T(M::WorktreeRemoveConfirm {
            Name: &View.Name,
            Files: &Changes.Files.to_string(),
            Commits: &Changes.Commits.to_string(),
        }),
        None => Locale.T(M::WorktreeRemoveUnknownConfirm { Name: &View.Name }),
    };
    let mut Rows = Text::default();
    Paragraph(&mut Rows, &Question, Role::Plain);
    Rows.Row(vec![Shown(&View.Path, Role::Dim)]);
    Body {
        Rows,
        ..Body::default()
    }
}
// The dialog that confirms closing the Session.
fn CloseBody(App: &App) -> Body {
    let mut Rows = Text::default();
    // The dialog opens only for a selected Session.
    if let Some(Session) = &App.Session {
        Rows.Row(vec![Shown(Session, Role::Strong)]);
    }
    Body {
        Rows,
        ..Body::default()
    }
}
fn ActivityBody(App: &App) -> Result<Body> {
    let mut Body = Body::Plain(&ViewText(
        &App.Activity,
        M::Loading,
        App,
        crate::Activity::Render,
    )?);
    // The dialog opens only with the step path it shows.
    if let Some(Path) = &App.ActivityPath {
        Body.Head.Row(vec![Shown(Path, Role::Dim)]);
    }
    Ok(Body)
}
fn JobBody(App: &App) -> Result<Body> {
    let Locale = &App.Locale;
    let mut Body = Body::Plain(&ViewText(
        &App.TaskDetail,
        M::Loading,
        App,
        crate::Effects::Job,
    )?);
    Body.Rows.Heading(Locale.T(M::JobOutput));
    Paragraph(
        &mut Body.Rows,
        &crate::Effects::JobOutputText(
            &App.TaskOutput.Entries,
            App.TaskOutput.Complete,
            App.TaskOutput.Truncated,
            Locale,
        ),
        Role::Plain,
    );
    Ok(Body)
}

#[cfg(test)]
mod Tests {
    use super::*;
    use crate::{Ports::ClientPort, Terminal::Keys::Keys, Workbench::View};
    use ratatui::{Terminal, backend::TestBackend};
    #[tokio::test]
    async fn ThreeLanguagesNarrowResizingAndApprovalKeepTheEditorIntact() {
        let Temp = tempfile::tempdir().unwrap();
        let Token = Temp.path().join("token");
        crate::Durable::ReplaceFile(&Token, b"Fixture").unwrap();
        for Language in ["en", "zh-Hans", "la"] {
            let Client = ClientPort::ConnectRemote("http://127.0.0.1:1", &Token)
                .await
                .unwrap();
            let mut App = App::NewIn(
                Client,
                Language,
                "Test",
                "remote:fixture",
                Keys::Load(None).unwrap(),
                Temp.path().join(Language),
                None,
            )
            .unwrap();
            App.Editor.Insert("中文 e\u{301} 👨‍👩‍👧‍👦\nunsent");
            let Before = App.Editor.Buffer.clone();
            App.Session = Some("s".into());
            let Snapshot = serde_json::json!({"Session":{"Id":"s","State":"Active","Recipe":{"Id":"Agent","Revision":1},"WorkspaceId":"w","CreatedAt":"now","Cursor":"1","Lifetime":"Persistent","Activity":"Idle"},"Cursor":"1","Messages":[],"Runs":[],"Approvals":[]});
            App.Admit(Snapshot, "s").unwrap();
            App.Workbench.Show(View::Session {
                Session: "s".into(),
            });
            App.ProjectionMut("s")
                .unwrap()
                .Transcript
                .Set(Text::Lines(&"A long model answer\n".repeat(200)));
            // A second pane shows the attention list beside the conversation.
            App.Workbench
                .Split(crate::Workbench::Split::Direction::Horizontal, View::Lobby);
            for (Width, Height) in [(100, 35), (30, 14), (8, 5), (120, 40)] {
                let mut Terminal = Terminal::new(TestBackend::new(Width, Height)).unwrap();
                Terminal.draw(|Frame| Draw(Frame, &mut App)).unwrap();
                assert_eq!(App.Editor.Buffer, Before);
                App.Dialog = Dialog::Help;
                Terminal.draw(|Frame| Draw(Frame, &mut App)).unwrap();
                assert_eq!(App.Editor.Buffer, Before);
                App.Dialog = Dialog::Approval(
                    serde_json::json!({"Id":"approval-exact","Call":{"Name":"Read","Arguments":{"Path":"value.txt"}}}),
                );
                Terminal.draw(|Frame| Draw(Frame, &mut App)).unwrap();
                assert_eq!(App.Editor.Buffer, Before);
                App.Dialog = Dialog::Candidates;
                App.CandidateView = Some(
                    serde_json::json!({"Selection":{"AttemptId":"sampling:a:1","ResultDigest":"a".repeat(64),"Owner":{"Kind":"Run","SessionId":"s","RunId":"r"},"Policy":{"Kind":"Manual"}},"Candidates":[{"Id":"choice-1","Blocks":[{"Kind":"Text","Text":"中文 e\u{301} 👨‍👩‍👧‍👦 preview"}]}]}),
                );
                Terminal.draw(|Frame| Draw(Frame, &mut App)).unwrap();
                assert_eq!(App.Editor.Buffer, Before);
                App.Dialog = Dialog::None;
            }
        }
    }
    /// An interface on a remote Host that is never reached, with Session `s` selected.
    async fn Fixture(
        Language: &str,
        Directory: &std::path::Path,
        Messages: serde_json::Value,
    ) -> App {
        let Token = Directory.join(format!("token-{Language}"));
        crate::Durable::ReplaceFile(&Token, b"Fixture").unwrap();
        let Client = ClientPort::ConnectRemote("http://127.0.0.1:1", &Token)
            .await
            .unwrap();
        let mut App = App::NewIn(
            Client,
            Language,
            "Test",
            "http://127.0.0.1:1",
            Keys::Load(None).unwrap(),
            Directory.join(Language),
            None,
        )
        .unwrap();
        App.Session = Some("s".into());
        let Snapshot = serde_json::json!({"Session":SessionView("s", "Active"),"Cursor":"1","Messages":Messages,"Runs":[],"Approvals":[]});
        App.Admit(Snapshot, "s").unwrap();
        App.Workbench.Show(View::Session {
            Session: "s".into(),
        });
        App
    }
    fn SessionView(Id: &str, State: &str) -> serde_json::Value {
        serde_json::json!({"Id":Id,"State":State,"Recipe":{"Id":"Agent","Revision":1},"WorkspaceId":"work","CreatedAt":"2026-12-06T01:09:00.000Z","Cursor":"1","Lifetime":"Persistent","Activity":"Idle"})
    }
    /// The screen as rows of text, as `draw` leaves it.
    fn Screen(App: &mut App, Width: u16, Height: u16) -> Vec<String> {
        let mut Terminal = Terminal::new(TestBackend::new(Width, Height)).unwrap();
        Terminal.draw(|Frame| Draw(Frame, App)).unwrap();
        let Buffer = Terminal.backend().buffer();
        Buffer
            .content
            .chunks(Width as usize)
            .map(|Row| Row.iter().map(|Cell| Cell.symbol()).collect())
            .collect()
    }
    /// Text without the cells a wide character leaves behind it.
    fn Squeezed(Text: &str) -> String {
        Text.chars().filter(|Character| *Character != ' ').collect()
    }
    #[tokio::test]
    async fn UserGutterFollowsDisplayLinesAndLeavesOtherSpeakersDistinct() {
        let Temp = tempfile::tempdir().unwrap();
        let mut App = Fixture(
            "zh-Hans",
            Temp.path(),
            serde_json::json!([
                {"Id":"Input","Role":"User","Blocks":[{"Kind":"Text","Text":"你好吗呀\n\nOK"}]},
                {"Id":"reply","Role":"Assistant","Blocks":[{"Kind":"Text","Text":"Hi"}]},
                {"Id":"Automatic","Role":"User","Source":{"Kind":"JobNotice","TaskId":"job-1","NominalUnixMs":0},
                 "Blocks":[{"Kind":"Text","Text":"notice"}]},
                {"Id":"tool-output","Role":"Tool","Blocks":[{"Kind":"Text","Text":"result"}]}
            ]),
        )
        .await;
        App.Rebuild().unwrap();
        let Transcript = &mut App.ProjectionMut("s").unwrap().Transcript;
        for (Width, UserLines) in [
            (32, vec!["▏ 你好吗呀", "▏", "▏ OK"]),
            (6, vec!["▏ 你好", "▏ 吗呀", "▏", "▏ OK"]),
            (2, vec!["你", "好", "吗", "呀", "", "OK"]),
        ] {
            Transcript.Reflow(Width);
            let Lines: Vec<_> = Transcript
                .Window(0, Transcript.Len())
                .iter()
                .map(|Line| Line.to_string().trim_end().to_owned())
                .collect();
            assert_eq!(&Lines[..UserLines.len()], &UserLines);
            assert!(
                Lines[UserLines.len()..]
                    .iter()
                    .all(|Row| !Row.starts_with('▏'))
            );
            if Width == 32 {
                assert_eq!(&Lines[3..7], &["", "Agent", "Hi", ""]);
                assert!(Lines.iter().any(|Row| Row.contains("job-1")));
                assert!(Lines.iter().any(|Row| Row == "notice"));
                assert!(Lines.iter().any(|Row| Row == "result"));
            }
        }
    }
    #[tokio::test]
    async fn ConversationShowsItsSpeakerAndKeepsMeasuredCountsInDetails() {
        let Temp = tempfile::tempdir().unwrap();
        for (Language, InputTitle) in [
            ("zh-Hans", "输入消息"),
            ("en", "Enter Message"),
            ("la", "Nuntium Scribe"),
        ] {
            let mut App = Fixture(
                Language,
                Temp.path(),
                serde_json::json!([
                    {"Id":"reply","Role":"Assistant","Blocks":[{"Kind":"Text","Text":"Salve!"}]}
                ]),
            )
            .await;
            let Locale = crate::Locale::New(Language);
            let Projection = App.ProjectionMut("s").unwrap();
            let mut Snapshot = Projection.State.Snapshot().clone();
            Snapshot["Session"]["Recipe"] = serde_json::json!({"Id":"Aurora@Coding","Revision":3});
            Snapshot["ContextMeasurement"] = serde_json::json!({
                "RequestId":"r","Binding":{"Id":"b","Revision":1},"Source":"Utf8Estimate",
                "InputTokens":5949,"ReservedOutputTokens":4096,"EffectiveContextTokens":131072,
                "ConfiguredContextTokens":131072,"RemainingInputTokens":121027,"Fits":true
            });
            Projection.State.ReplaceSnapshot(Snapshot).unwrap();
            Projection.Invalidate();
            App.Rebuild().unwrap();
            let Rows = Screen(&mut App, 132, 32);
            assert!(
                Rows.iter()
                    .any(|Row| Squeezed(Row).contains(&Squeezed(&format!("{InputTitle} · s"))))
            );
            assert!(
                Rows.iter().any(|Row| Row.contains("Aurora@Coding")),
                "{Rows:?}"
            );
            assert!(Rows.iter().all(|Row| !Row.contains("Aurora@Coding@")));
            assert!(Rows.iter().any(|Row| Row.contains("Salve!")));
            assert!(!Rows.iter().any(|Row| Row.contains("121027")));
            App.Dialog = Dialog::Context;
            let Details = Squeezed(&Screen(&mut App, 132, 32).join("\n"));
            for Count in ["5949", "4096", "131072", "121027"] {
                assert!(Details.contains(Count));
            }
            assert!(Details.contains(&Squeezed(&Locale.T(M::ContextSourceEstimate))));
            App.Dialog = Dialog::None;
            let Projection = App.ProjectionMut("s").unwrap();
            let mut Snapshot = Projection.State.Snapshot().clone();
            Snapshot["ContextMeasurement"]["Fits"] = serde_json::json!(false);
            Projection.State.ReplaceSnapshot(Snapshot).unwrap();
            Projection.Invalidate();
            App.Rebuild().unwrap();
            let Warning = Squeezed(&Locale.T(M::ContextBlocked));
            assert!(
                Screen(&mut App, 132, 32)
                    .iter()
                    .any(|Row| Squeezed(Row).contains(&Warning))
            );
        }
    }
    #[tokio::test]
    async fn ThemePreviewStylesTheWholeFrameAndReopeningLoadsTheSavedChoice() {
        use crate::Present::Depth;
        use crate::Terminal::Theme::Theme;
        let Temp = tempfile::tempdir().unwrap();
        let mut App = Fixture("en", Temp.path(), serde_json::json!([])).await;
        App.Clock = || 1_796_526_000.0;
        for Depth in [Depth::Full, Depth::Indexed] {
            App.Depth = Depth;
            for (Index, Theme) in Theme::All.iter().enumerate() {
                App.Dialog = Dialog::Theme(Index);
                let mut Terminal = Terminal::new(TestBackend::new(110, 30)).unwrap();
                Terminal.draw(|Frame| Draw(Frame, &mut App)).unwrap();
                let Buffer = Terminal.backend().buffer();
                let Palette = Theme.PaletteAt(Depth, -20.0);
                assert_eq!(Buffer[(0, 0)].fg, Palette.Accent);
                assert_eq!(Buffer[(0, 0)].bg, Palette.Background);
                assert_eq!(Buffer[(0, 29)].bg, Palette.Background);
                assert_eq!(App.Theme, Theme::Terminal);
            }
        }
        Theme::Aurora.Save(&Temp.path().join("en")).unwrap();
        drop(App);
        let App = Fixture("en", Temp.path(), serde_json::json!([])).await;
        assert_eq!(App.Theme, Theme::Aurora);
    }
    #[tokio::test]
    async fn UserBackgroundReachesBothEdgesAndStopsAtTheSeparator() {
        use crate::Terminal::Theme::Theme;
        let Temp = tempfile::tempdir().unwrap();
        let mut App = Fixture(
            "en",
            Temp.path(),
            serde_json::json!([
                {"Id":"u","Role":"User","Blocks":[{"Kind":"Text","Text":"first\n\nlast"}]},
                {"Id":"a","Role":"Assistant","Blocks":[{"Kind":"Text","Text":"reply"}]}
            ]),
        )
        .await;
        App.Rebuild().unwrap();
        App.Clock = || 1_796_526_000.0;
        for Depth in [crate::Present::Depth::Full, crate::Present::Depth::Indexed] {
            App.Depth = Depth;
            for Theme in Theme::All {
                App.Theme = Theme;
                let Colors = Theme.PaletteAt(Depth, -20.0);
                let mut Terminal = Terminal::new(TestBackend::new(80, 30)).unwrap();
                Terminal.draw(|Frame| Draw(Frame, &mut App)).unwrap();
                let Buffer = Terminal.backend().buffer();
                // A three-column sidebar and the frame precede the transcript.
                let Row = (0..30).find(|Y| Buffer[(4, *Y)].symbol() == "▏").unwrap();
                assert_ne!(Colors.UserBackground, Colors.Background);
                for Y in Row..Row + 3 {
                    for X in 4..79 {
                        assert_eq!(Buffer[(X, Y)].bg, Colors.UserBackground);
                    }
                }
                for Y in Row + 3..Row + 6 {
                    assert_eq!(Buffer[(4, Y)].bg, Colors.Background);
                }
            }
        }
    }
    #[tokio::test]
    async fn IdleConversationUsesTheNoticeRowUntilFeedbackIsNeeded() {
        let Temp = tempfile::tempdir().unwrap();
        let mut App = Fixture("en", Temp.path(), serde_json::json!([])).await;
        let Idle = Screen(&mut App, 110, 30);
        let Input = Idle
            .iter()
            .position(|Row| Row.contains("Enter Message"))
            .unwrap();
        assert!(Idle[Input - 1].contains('└'));
        assert_eq!(Idle.join("\n").matches("Ready").count(), 1);

        App.Notice = "Message delivery failed".into();
        let Warning = Screen(&mut App, 110, 30);
        assert!(Warning[Input - 1].contains("Message delivery failed"));
        assert!(Warning[Input - 2].contains('└'));
        App.Pending = true;
        let Pending = Screen(&mut App, 110, 30);
        assert!(Pending[Input - 1].contains(&App.Locale.T(M::SubmissionUncertain)));
        App.Submitting = true;
        let Sending = Screen(&mut App, 110, 30);
        assert!(Sending[Input - 1].contains("Message delivery failed"));
    }
    #[tokio::test]
    async fn TheHeaderIsOneLineAndADialogIsSizedWithItsKeysInItsLastRow() {
        let Temp = tempfile::tempdir().unwrap();
        for Language in ["en", "zh-Hans", "la"] {
            let mut App = Fixture(Language, Temp.path(), serde_json::json!([])).await;
            let Locale = crate::Locale::New(Language);
            let Rows = Screen(&mut App, 100, 30);
            let First = Squeezed(&Rows[0]);
            assert!(First.starts_with("✦ArmillaryCLI"), "{First}");
            assert!(First.contains(&Squeezed(&Locale.T(M::TuiIdle))) && First.contains("work"));
            let Host = Locale.T(M::HostRemote {
                Server: "http://127.0.0.1:1",
            });
            assert!(First.ends_with(&Squeezed(&Host)), "{First}");
            // The panes start on the second line.
            assert!(Rows[1].contains("│ 1:1"), "{}", Rows[1]);
            // A narrow line gives up the Host and keeps the state.
            let Narrow = Squeezed(&Screen(&mut App, 44, 20)[0]);
            assert!(Narrow.contains("work") && !Narrow.contains("127.0.0.1"));

            App.Dialog = Dialog::Close;
            let Rows = Screen(&mut App, 100, 30);
            let Title = Squeezed(&Locale.T(M::Close));
            let Top = Rows
                .iter()
                .position(|Row| Row.contains('┌') && Squeezed(Row).contains(&Title))
                .unwrap();
            let Bottom = (Top..Rows.len())
                .find(|Index| Rows[*Index].contains('└') && !Rows[*Index].starts_with('└'))
                .unwrap();
            // Smaller than the screen, and the keys are the last inner row.
            assert!(Bottom - Top < 8, "{Rows:#?}");
            assert!(Rows[Top].find('┌').unwrap() > 10);
            assert!(Squeezed(&Rows[Bottom - 1]).contains(&Squeezed(&Locale.T(M::TuiCloseKeys))));
            assert!(Rows[Top + 1].contains('s'));
            // A screen without room for a margin gives a long dialog all of it.
            App.Dialog = Dialog::Help;
            let Small = Screen(&mut App, 40, 12);
            assert!(
                Small[0].starts_with('┌') && Small[11].starts_with('└'),
                "{Small:#?}"
            );
            App.Dialog = Dialog::None;
        }
    }
    #[tokio::test]
    async fn TheJumpListMarksOneSessionAndHelpListsEveryKey() {
        let Temp = tempfile::tempdir().unwrap();
        for Language in ["en", "zh-Hans", "la"] {
            let mut App = Fixture(Language, Temp.path(), serde_json::json!([])).await;
            let Locale = crate::Locale::New(Language);
            App.Sessions = [
                "7c3576dc-4aec-48f1-8926-69c8a2021c88",
                "140d76f7-7ba5-4170-91a1-92c8d51c16c2",
            ]
            .into_iter()
            .zip(["Active", "Closed"])
            .map(|(Id, State)| crate::Terminal::Controller::SessionRow {
                Id: Id.into(),
                View: SessionView(Id, State),
            })
            .collect();
            App.Selected = 1;
            App.Dialog = Dialog::Sessions;
            let Rows = Screen(&mut App, 110, 30);
            let Jump = Squeezed(&Rows.join(""));
            assert!(Jump.contains(&Squeezed(&Locale.T(M::JumpTitle))));
            let First = Rows
                .iter()
                .position(|Row| Row.contains("7c3576dc"))
                .expect("First Session");
            assert!(
                Rows[First].contains("Agent") && Rows[First].contains("work"),
                "{Rows:#?}"
            );
            assert!(!Rows[First].contains('›'));
            assert!(Rows[First + 1].contains("140d76f7") && Rows[First + 1].contains('›'));
            assert_eq!(Jump.matches('›').count(), 1);
            // Join the wrapped key legend inside the dialog, excluding its frame and the pane behind it.
            let Legend = Rows[First + 2..]
                .iter()
                .take_while(|Row| !Row.contains('└'))
                .filter_map(|Row| Row.split('│').nth(1))
                .collect::<String>();
            assert_eq!(Squeezed(&Legend), Squeezed(&Locale.T(M::TuiSessionKeys)));
            // The selected title yields to the Recipe and workspace on a narrow screen.
            App.Titles
                .insert(App.Sessions[1].Id.clone(), "second ".repeat(20));
            let Narrow = Screen(&mut App, 60, 24);
            let Marked = Narrow.iter().position(|Row| Row.contains('›')).unwrap();
            assert!(
                Narrow[Marked].contains("second") && Narrow[Marked].contains('…'),
                "{Narrow:#?}"
            );
            assert!(Narrow[Marked].contains("Agent") && Narrow[Marked].contains("work"));
            assert!(Narrow[Marked - 1].contains("7c3576dc"), "{Narrow:#?}");

            App.Dialog = Dialog::Help;
            let Help = Squeezed(&Screen(&mut App, 120, 70).join(""));
            for Heading in [M::HelpKeys, M::HelpWorkbench, M::Commands] {
                assert!(Help.contains(&Squeezed(&Locale.T(Heading))));
            }
            for (Key, Action) in App.Keys.Listed(&Locale) {
                assert!(
                    Help.contains(&Squeezed(&format!("{Key}  {Action}"))),
                    "{Key} {Action}"
                );
            }
        }
    }
    #[tokio::test]
    async fn TheTranscriptShowsToolWorkAsRowsWithoutTheBlockJson() {
        let Temp = tempfile::tempdir().unwrap();
        let Messages = serde_json::json!([
            {"Id":"m1","Role":"User","Blocks":[{"Kind":"Text","Text":"read it"}]},
            {"Id":"m2","Role":"Assistant","Blocks":[{"Kind":"ToolCall","ToolCall":{"Id":"call-1","Name":"Read","Arguments":{"Path":"value.txt"}}}]},
            {"Id":"m3","Role":"Tool","Blocks":[{"Kind":"ToolResult","ToolResult":{"CallId":"call-1","Name":"Read","Content":{"Text":"fixture \u{1b}[2J text","Truncated":false},"IsError":false,"Artifacts":[]}}]},
            {"Id":"m4","Role":"Tool","Blocks":[{"Kind":"ToolResult","ToolResult":{"CallId":"call-2","Name":"Exec","Content":"exit 2","IsError":true,"Artifacts":[]}}]},
        ]);
        let mut App = Fixture("en", Temp.path(), Messages).await;
        App.Rebuild().unwrap();
        let Rows = Screen(&mut App, 100, 40);
        let Text = Rows.join("\n");
        assert!(Text.contains("✓ Read value.txt"), "{Text}");
        assert!(Text.contains("✗ Exec") && Text.contains("exit 2"));
        assert!(!Text.contains("Fixture"));
        // The details show the content.
        App.Details = true;
        App.Invalidate();
        App.Rebuild().unwrap();
        let Text = Screen(&mut App, 100, 40).join("\n");
        assert!(Text.contains("Truncated  false"));
        // The escape character does not reach the screen, and the block's own fields are not shown.
        assert!(!Text.contains('\u{1b}') && Text.contains("[2J text"));
        assert!(!Text.contains("CallId") && !Text.contains("\"kind\""));
    }
}
