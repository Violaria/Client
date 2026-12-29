//! What the Host did over a period: model calls, tokens, Sessions and active days. Days are UTC.
use crate::{
    Locale,
    Messages::Message as M,
    Ports::{ClientPort, Command, GatewayCommand, SessionCommand},
    Present::{Detail, Dim, Plain, Role, Row, Span, Table, Text},
    Transport::{Failure, Result},
    Wire,
};
use ArmillaryProtocol::{GatewayAttemptView, GatewayUsagePage, SessionView};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use time::OffsetDateTime;

pub const DayMilliseconds: u64 = 86_400_000;
/// Records of one page, the most the Host gives.
const PageSize: u64 = 200;
/// Models listed.
const ModelRows: usize = 10;

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Statistics {
    pub FromUnixMs: u64,
    pub UntilUnixMs: u64,
    pub Calls: u64,
    pub InputTokens: u64,
    pub OutputTokens: u64,
    pub Sessions: u64,
    /// The calls of each model.
    pub Models: BTreeMap<String, u64>,
    /// The calls of each active day, by days since 1970.
    pub Days: BTreeMap<u64, u64>,
    /// The calls of each hour of the day.
    pub Hours: [u64; 24],
}
pub async fn Gather(Client: &ClientPort, From: u64, Until: u64) -> Result<Statistics> {
    let mut Statistics = Statistics {
        FromUnixMs: From,
        UntilUnixMs: Until,
        ..Statistics::default()
    };
    let mut Counted = BTreeSet::new();
    let mut After = None;
    loop {
        let mut Input = json!({"FromUnixMs":From,"UntilUnixMs":Until,"Limit":PageSize});
        if let Some(After) = After {
            Input["AfterSequence"] = json!(After);
        }
        let Page: GatewayUsagePage = Wire::Decode(
            &Client
                .Request(Command::Gateway(GatewayCommand {
                    Operation: crate::Registry::GatewayOperation::UsageQuery,
                    Input,
                }))
                .await?,
        )?;
        for Item in &Page.Items {
            Statistics.Count(Item, Counted.insert(Item.Call.CallId.clone()))?;
        }
        After = Page.NextSequence;
        if After.is_none() {
            break;
        }
    }
    let Sessions: Vec<SessionView> = Wire::Decode(
        &Client
            .Request(Command::Session(SessionCommand::List))
            .await?,
    )?;
    for Session in Sessions {
        let Created = OffsetDateTime::parse(
            &Session.CreatedAt,
            &time::format_description::well_known::Rfc3339,
        )
        .map_err(|Error| Failure::New("Protocol.Invalid", Error.to_string()))?;
        let Created = Created.unix_timestamp_nanos() / 1_000_000;
        Statistics.Sessions += u64::from((i128::from(From)..i128::from(Until)).contains(&Created));
    }
    Ok(Statistics)
}
/// The number of a usage quantity; amounts other than whole numbers are not token counts.
pub(crate) fn AttemptTokens(View: &GatewayAttemptView, Metric: &str) -> Result<u64> {
    Tokens(View, Metric)
}
fn Tokens(View: &GatewayAttemptView, Metric: &str) -> Result<u64> {
    let Some(Usage) = &View.Attempt.Usage else {
        return Ok(0);
    };
    let mut Total = 0;
    for Quantity in &Usage.Quantities {
        if Quantity.Metric == Metric
            && Quantity.Unit == "Token"
            && let Some(Amount) = &Quantity.Quantity
        {
            Total += Amount.parse::<u64>().map_err(|Error| {
                Failure::New("Protocol.Invalid", format!("Usage quantity: {Error}"))
            })?;
        }
    }
    Ok(Total)
}
/// The date of a day since 1970.
fn Date(Day: u64) -> String {
    let Date = i64::try_from(Day)
        .ok()
        .and_then(|Day| OffsetDateTime::from_unix_timestamp(Day * 86_400).ok());
    match Date {
        Some(Time) => Time.date().to_string(),
        None => Day.to_string(),
    }
}
/// The period of a calendar year, which ends now when the year has not.
pub fn Year(Number: i32, Now: u64) -> Result<(u64, u64)> {
    let Start = |Year| {
        time::Date::from_calendar_date(Year, time::Month::January, 1)
            .ok()
            .and_then(|Date| u64::try_from(Date.midnight().assume_utc().unix_timestamp()).ok())
            .map(|Seconds| Seconds * 1000)
            .ok_or_else(|| Failure::New("Argument.Year", format!("Year {Number}")))
    };
    let (From, Until) = (Start(Number)?, Start(Number + 1)?.min(Now));
    if From >= Until {
        return Err(Failure::New("Argument.Year", format!("Year {Number}")));
    }
    Ok((From, Until))
}
pub fn Now() -> u64 {
    let Elapsed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("The clock is past 1970");
    Elapsed.as_millis() as u64
}
pub fn ThisYear() -> i32 {
    OffsetDateTime::now_utc().year()
}

impl Statistics {
    fn Count(&mut self, View: &GatewayAttemptView, First: bool) -> Result<()> {
        self.InputTokens += Tokens(View, "Input")?;
        self.OutputTokens += Tokens(View, "Output")?;
        // A call that was tried again is one call.
        if First {
            self.Calls += 1;
            let At = View.Call.CreatedAtUnixMs;
            *self.Days.entry(At / DayMilliseconds).or_default() += 1;
            self.Hours[(At % DayMilliseconds / (DayMilliseconds / 24)) as usize] += 1;
            if let Some(Model) = &View.Attempt.Decision.Target.Model {
                *self.Models.entry(Model.clone()).or_default() += 1;
            }
        }
        Ok(())
    }
    /// The most days in a row with a call.
    fn Streak(&self) -> u64 {
        let (mut Longest, mut Current, mut Last) = (0, 0, None);
        for Day in self.Days.keys() {
            Current = if Last == Day.checked_sub(1) && Last.is_some() {
                Current + 1
            } else {
                1
            };
            Longest = Longest.max(Current);
            Last = Some(*Day);
        }
        Longest
    }
    /// The day with the most calls; the first of equal ones.
    fn Busiest(&self) -> Option<(u64, u64)> {
        let mut Days = self.Days.iter().map(|(Day, Calls)| (*Day, *Calls));
        let First = Days.next()?;
        Some(Days.fold(First, |Best, Day| if Day.1 > Best.1 { Day } else { Best }))
    }
    fn Ranked(&self) -> Vec<(&String, u64)> {
        let mut Models: Vec<_> = self
            .Models
            .iter()
            .map(|(Name, Calls)| (Name, *Calls))
            .collect();
        Models.sort_by_key(|Model| std::cmp::Reverse(Model.1));
        Models
    }
    /// One column for each week and one row for each weekday, from Monday.
    fn Calendar(&self) -> Vec<Row> {
        let First = self.FromUnixMs / DayMilliseconds;
        let Last = (self.UntilUnixMs.saturating_sub(1)) / DayMilliseconds;
        let Most = self.Busiest().map_or(1, |(_, Calls)| Calls);
        // 1 January 1970 was a Thursday, so day 4 is a Monday.
        let Monday = First - (First + 3) % 7;
        (0..7)
            .map(|Weekday| {
                (Monday + Weekday..=Last)
                    .step_by(7)
                    .map(|Day| {
                        if Day < First {
                            return Plain(" ");
                        }
                        match self.Days.get(&Day) {
                            None => Dim("·"),
                            Some(Calls) => {
                                let Level = (Calls * 4).div_ceil(Most).clamp(1, 4) as usize;
                                Span(["░", "▒", "▓", "█"][Level - 1], Role::Accent)
                            }
                        }
                    })
                    .collect()
            })
            .collect()
    }
    pub fn Text(&self, Locale: &Locale) -> Text {
        let mut Text = Text::default();
        let mut Detail = Detail::default();
        Detail
            .Text(Locale.T(M::StatisticsCalls), self.Calls.to_string())
            .Text(Locale.T(M::StatisticsInput), self.InputTokens.to_string())
            .Text(Locale.T(M::StatisticsOutput), self.OutputTokens.to_string())
            .Text(Locale.T(M::Sessions), self.Sessions.to_string())
            .Text(Locale.T(M::StatisticsDays), self.Days.len().to_string())
            .Text(Locale.T(M::StatisticsStreak), self.Streak().to_string());
        if let Some((Day, Calls)) = self.Busiest() {
            Detail.Text(
                Locale.T(M::StatisticsBusiest),
                format!("{} · {Calls}", Date(Day)),
            );
        }
        Text.Rows(Detail.Rows());
        Text.Blank();
        Text.Rows(self.Calendar());
        if !self.Models.is_empty() {
            Text.Blank();
            let mut Table =
                Table::New([Locale.T(M::StatisticsModel), Locale.T(M::StatisticsCalls)]);
            for (Name, Calls) in self.Ranked().into_iter().take(ModelRows) {
                Table.Push(vec![vec![Plain(Name)], vec![Plain(Calls.to_string())]]);
            }
            Text.Rows(Table.Rows(None));
        }
        Text
    }
    /// The story of the period, told line by line.
    pub fn Review(&self, Locale: &Locale, Year: i32) -> Text {
        let mut Text = Text::default();
        let Year = Year.to_string();
        Text.Row(vec![Span("    ·    ✦        ·       ✧     ·", Role::Dim)]);
        Text.Row(vec![
            Span("  ✧    ", Role::Dim),
            Span(Locale.T(M::ReviewTitle { Year: &Year }), Role::Accent),
            Span("    ✦", Role::Dim),
        ]);
        Text.Row(vec![Span("       ·       ✧     ·      ·", Role::Dim)]);
        Text.Blank();
        let Some((Day, Most)) = self.Busiest() else {
            Text.Row(vec![Plain(Locale.T(M::ReviewEmpty))]);
            return Text;
        };
        let mut Tell = |Line: String| {
            Text.Row(vec![Plain(Line)]);
            Text.Blank();
        };
        Tell(Locale.T(M::ReviewCalls {
            Calls: &self.Calls.to_string(),
            Sessions: &self.Sessions.to_string(),
        }));
        Tell(Locale.T(M::ReviewTokens {
            Input: &self.InputTokens.to_string(),
            Output: &self.OutputTokens.to_string(),
        }));
        Tell(Locale.T(M::ReviewDays {
            Days: &self.Days.len().to_string(),
            Streak: &self.Streak().to_string(),
        }));
        Tell(Locale.T(M::ReviewBusiest {
            Date: &Date(Day),
            Calls: &Most.to_string(),
        }));
        if let Some((Hour, _)) = self
            .Hours
            .iter()
            .enumerate()
            .rev()
            .max_by_key(|(_, Calls)| **Calls)
        {
            Tell(Locale.T(M::ReviewHour {
                Hour: &format!("{Hour:02}:00"),
            }));
        }
        if let Some((Model, Calls)) = self.Ranked().first() {
            Tell(Locale.T(M::ReviewModel {
                Model,
                Calls: &Calls.to_string(),
            }));
        }
        Text.Rows(self.Calendar());
        Text
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    fn Statistics(Days: &[(u64, u64)]) -> Statistics {
        Statistics {
            FromUnixMs: 4 * DayMilliseconds,
            UntilUnixMs: 25 * DayMilliseconds,
            Days: Days.iter().copied().collect(),
            ..Statistics::default()
        }
    }
    #[test]
    fn StreaksAndTheBusiestDayComeFromActiveDays() {
        let Found = Statistics(&[(5, 1), (6, 9), (7, 2), (10, 9), (11, 1)]);
        assert_eq!(Found.Streak(), 3);
        assert_eq!(Found.Busiest(), Some((6, 9)));
        assert_eq!(Statistics(&[]).Streak(), 0);
        assert_eq!(Statistics(&[(0, 1)]).Streak(), 1);
        assert_eq!(Date(0), "1970-01-01");
    }
    #[test]
    fn CalendarHasAColumnForEachWeek() {
        let Rows = Statistics(&[(4, 8), (12, 1)]).Calendar();
        assert_eq!(Rows.len(), 7);
        // Day 4 is a Monday; the period holds three weeks.
        let Shown = |Row: &Row| {
            Row.iter()
                .map(|Span| Span.Text.as_str())
                .collect::<String>()
        };
        assert_eq!(Shown(&Rows[0]), "█··");
        assert_eq!(Shown(&Rows[1]), "·░·");
    }
    #[test]
    fn AYearEndsNowAtTheLatest() {
        assert_eq!(
            Year(1971, 400 * DayMilliseconds).unwrap(),
            (365 * DayMilliseconds, 400 * DayMilliseconds)
        );
        assert_eq!(
            Year(1970, 400 * DayMilliseconds).unwrap(),
            (0, 365 * DayMilliseconds)
        );
        assert!(Year(1980, 400 * DayMilliseconds).is_err());
    }
}
