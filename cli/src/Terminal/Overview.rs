//! The Host overview a pane shows, top-down in one column: the Host and its
//! readings, its devices, its Sessions by state, its model instances, the
//! gateway usage of the local day and the monthly budgets. A part whose data
//! is not read yet is left out; one whose reading failed gives its fault.
use super::{Controller::App, Style::Shown, View::Money};
use crate::{
    CompactionWindow::Label as Tokens,
    Messages::Message as M,
    Present::{Dim, Plain, Role, Row, Span, Text},
    Transport::Result,
    Workbench::Sidebar::{State, StateOf},
};
use ratatui::{Frame, layout::Rect, widgets::Paragraph};

/// A mark for something that works, or does not.
fn Light(Works: bool) -> crate::Present::Span {
    if Works {
        Span("●", Role::Good)
    } else {
        Span("●", Role::Bad)
    }
}
/// The fault of a reading in one row.
fn Fault<Found>(App: &App, Reading: &Result<Found>) -> Option<Row> {
    Reading
        .as_ref()
        .err()
        .map(|Error| vec![Plain("  "), Span(App.FaultText(Error), Role::Bad)])
}

/// Cells laid out in as many columns as fit, each as wide as the widest cell.
fn Columns(Cells: Vec<Row>, Width: usize) -> Vec<Row> {
    let Wide = Cells
        .iter()
        .map(|Cell| crate::Present::Width(Cell))
        .max()
        .map_or(0, |Wide| Wide + 3);
    let PerRow = (Width.saturating_sub(2) / Wide.max(1)).max(1);
    Cells
        .chunks(PerRow)
        .map(|Chunk| {
            let mut Row = vec![Plain("  ")];
            for Cell in Chunk {
                let Gap = Wide - crate::Present::Width(Cell);
                Row.extend(Cell.iter().cloned());
                Row.push(Plain(" ".repeat(Gap)));
            }
            Row
        })
        .collect()
}
pub(super) fn Draw(Frame: &mut Frame, App: &mut App, Area: Rect, Focused: bool) {
    let Width = (Area.width as usize).max(1);
    let Rows = Overview(App, Width).Reflow(Width);
    // The focused overview scrolls from its top; the others show their top.
    let Most = Rows.len().saturating_sub(Area.height as usize);
    let Skip = if Focused {
        App.OverviewScroll = App.OverviewScroll.min(Most);
        App.OverviewScroll
    } else {
        0
    };
    let Lines: Vec<_> = Rows
        .iter()
        .skip(Skip)
        .take(Area.height as usize)
        .map(|Row| super::Style::Line(Row))
        .collect();
    Frame.render_widget(Paragraph::new(Lines), Area);
}

fn Usage(App: &App, Text: &mut Text) {
    let Locale = &App.Locale;
    let Readings = &App.Readings;
    match &Readings.Today {
        Some(Ok(Today)) => {
            Text.Heading(Locale.T(M::OverviewUsage));
            let mut Row = vec![
                Plain("  "),
                Plain(Locale.T(M::OverviewToday {
                    Calls: &Today.Calls.to_string(),
                    Input: &Tokens(Today.InputTokens),
                    Output: &Tokens(Today.OutputTokens),
                })),
            ];
            for (Currency, Amount) in &Today.Costs {
                Row.push(Span(
                    format!(" · {}", Money(*Amount, Currency)),
                    Role::Accent,
                ));
            }
            Text.Row(Row);
        }
        Some(Failed) => {
            Text.Heading(Locale.T(M::OverviewUsage));
            Text.Rows(Fault(App, Failed));
        }
        None => {}
    }
    match &Readings.Budgets {
        Some(Ok(Budgets)) if !Budgets.is_empty() => {
            Text.Heading(Locale.T(M::OverviewBudgets));
            for Budget in Budgets {
                let Low = Budget.Remaining < Budget.Amount * 0.1;
                Text.Row(vec![
                    Plain("  "),
                    Span(
                        Locale.T(M::OverviewBudget {
                            Name: &format!("{}/{}", Budget.Group, Budget.Limit),
                            Used: &Money(Budget.Used, &Budget.Currency),
                            Limit: &Money(Budget.Amount, &Budget.Currency),
                            Remaining: &Money(Budget.Remaining, &Budget.Currency),
                        }),
                        if Low { Role::Warn } else { Role::Plain },
                    ),
                ]);
            }
        }
        Some(Ok(_)) | None => {}
        Some(Failed) => {
            Text.Heading(Locale.T(M::OverviewBudgets));
            Text.Rows(Fault(App, Failed));
        }
    }
}

fn Overview(App: &App, Width: usize) -> Text {
    let Locale = &App.Locale;
    let Readings = &App.Readings;
    let mut Text = Text::default();
    // The Host and whether it answers.
    let mut Head = vec![
        Span("✦ ", Role::Accent),
        Shown(crate::App::HostLabel(Locale, &App.Host), Role::Strong),
    ];
    match &Readings.Health {
        Some(Ok(_)) => Head.extend([
            Plain("  "),
            Light(true),
            Dim(format!(" {}", Locale.T(M::Connected))),
        ]),
        Some(Err(_)) => Head.extend([
            Plain("  "),
            Light(false),
            Dim(format!(" {}", Locale.T(M::HostReconnecting))),
        ]),
        None => {}
    }
    Text.Row(Head);
    match &Readings.Health {
        Some(Ok(Health)) => {
            Text.Heading(Locale.T(M::HostHealth));
            let mut Row = vec![Plain("  ")];
            for (Index, (Name, Works)) in [
                (M::HostService, Health.Alive),
                (M::HostStorage, Health.StorageReady),
                (M::HostWeb, Health.WebAvailable),
            ]
            .into_iter()
            .enumerate()
            {
                if Index > 0 {
                    Row.push(Plain("   "));
                }
                Row.extend([Light(Works), Plain(format!(" {}", Locale.T(Name)))]);
            }
            Text.Row(Row);
            // The resource groups in columns: a mark, the name, and what is
            // available of the capacity, with the queue when one waits.
            let Cells: Vec<Row> = Health
                .ResourceGroups
                .iter()
                .flatten()
                .map(|Group| {
                    let mut Cell = vec![
                        Light(Group.Available > 0),
                        Shown(format!(" {} ", Group.Name), Role::Plain),
                        Dim(format!("{}/{}", Group.Available, Group.Capacity)),
                    ];
                    if Group.Queued > 0 {
                        Cell.push(Span(
                            format!(" {} {}", Locale.T(M::HostQueued), Group.Queued),
                            Role::Warn,
                        ));
                    }
                    Cell
                })
                .collect();
            if !Cells.is_empty() {
                Text.Row(vec![Dim(format!("  {}", Locale.T(M::HostResourceGroups)))]);
                Text.Rows(Columns(Cells, Width));
            }
        }
        Some(Failed) => {
            Text.Heading(Locale.T(M::HostHealth));
            Text.Rows(Fault(App, Failed));
        }
        None => {}
    }
    Usage(App, &mut Text);
    // The devices in the sidebar's order, the server first.
    let Places = App.Places();
    let mut Devices: Vec<(Option<&String>, bool, u64)> = Vec::new();
    for Place in &Places {
        match Devices
            .iter_mut()
            .find(|(Device, _, _)| *Device == Place.Device.as_ref())
        {
            Some((_, Online, Count)) => {
                *Online |= Place.Online;
                *Count += 1;
            }
            None => Devices.push((Place.Device.as_ref(), Place.Online, 1)),
        }
    }
    if !Devices.is_empty() {
        Text.Heading(Locale.T(M::OverviewDevices));
        for (Device, Online, Count) in Devices {
            let Name = match Device {
                Some(Device) => Device.clone(),
                None => Locale.T(M::HostWorkspace),
            };
            let Row = vec![
                Plain("  "),
                if Online { Light(true) } else { Dim("○") },
                Shown(
                    format!(" {Name}  "),
                    if Online { Role::Plain } else { Role::Dim },
                ),
                Dim(if Online {
                    Locale.T(M::OverviewWorkspaces { Count })
                } else {
                    Locale.T(M::DeviceOffline)
                }),
            ];
            Text.Row(Row);
        }
    }
    // The Sessions by state, the most urgent first.
    let mut Counts = [0_u64; State::All.len()];
    for Session in App
        .Listing
        .iter()
        .filter(|Session| Session["Archived"] != true)
    {
        let Some(Id) = Session["Id"].as_str() else {
            continue;
        };
        let Found = StateOf(Session["Activity"].as_str(), &App.Attention, Id);
        if let Some(Index) = State::All.iter().position(|Known| *Known == Found) {
            Counts[Index] += 1;
        }
    }
    if Counts.iter().any(|Count| *Count > 0) {
        Text.Heading(Locale.T(M::Sessions));
        let mut Row = vec![Plain("  ")];
        for (State, Count) in State::All.into_iter().zip(Counts) {
            if Count == 0 {
                continue;
            }
            if Row.len() > 1 {
                Row.push(Plain("   "));
            }
            if let Some(Mark) = super::Sidebar::MarkSpan(State) {
                Row.extend([Mark, Plain(" ")]);
            }
            Row.push(Plain(format!(
                "{} {Count}",
                Locale.State(super::Sidebar::StateCode(State))
            )));
        }
        Text.Row(Row);
    }
    match &Readings.Instances {
        Some(Ok(Instances)) if !Instances.is_empty() => {
            Text.Heading(Locale.T(M::OverviewInstances));
            // The instances in columns: a mark, the name, and the health
            // when it is not healthy.
            let Rank = |Instance: &&crate::HostReadings::Instance| match (
                Instance.Enabled,
                Instance.Ready,
                Instance.Health.as_str(),
            ) {
                (true, false, _) => 0,
                (true, true, "Healthy") => 2,
                (true, true, _) => 1,
                (false, _, _) => 3,
            };
            let mut Sorted: Vec<&crate::HostReadings::Instance> = Instances.iter().collect();
            Sorted.sort_by_key(Rank);
            let Cells: Vec<Row> = Sorted
                .into_iter()
                .map(|Instance| {
                    let Mark = match (Instance.Enabled, Instance.Ready, Instance.Health.as_str()) {
                        (false, _, _) => Dim("○"),
                        (true, true, "Healthy") => Span("●", Role::Good),
                        (true, true, _) => Span("●", Role::Warn),
                        (true, false, _) => Span("●", Role::Bad),
                    };
                    let mut Cell = vec![Mark, Shown(format!(" {}", Instance.Name), Role::Plain)];
                    if Instance.Health != "Healthy" {
                        Cell.push(Shown(format!(" {}", Instance.Health), Role::Dim));
                    }
                    Cell
                })
                .collect();
            Text.Rows(Columns(Cells, Width));
        }
        Some(Ok(_)) | None => {}
        Some(Failed) => {
            Text.Heading(Locale.T(M::OverviewInstances));
            Text.Rows(Fault(App, Failed));
        }
    }
    Text
}
