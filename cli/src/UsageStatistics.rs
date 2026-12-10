//! What the Host did over a period: model calls, tokens, Sessions and active days. Days are UTC.
use crate::{
    Locale,
    Messages::Message as M,
    Ports::{ClientPort, Command, GatewayCommand, SessionCommand},
    Present::{Detail, Role, Row, Table, Text, dim, plain, span},
    Transport::{Failure, Result},
    Wire,
};
use ArmillaryProtocol::{GatewayAttemptView, GatewayUsagePage, SessionView};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use time::OffsetDateTime;

pub const DAY: u64 = 86_400_000;
/// Records of one page, the most the Host gives.
const PAGE: u64 = 200;
/// Models listed.
const MODELS: usize = 10;

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Statistics {
    pub fromUnixMs: u64,
    pub untilUnixMs: u64,
    pub calls: u64,
    pub inputTokens: u64,
    pub outputTokens: u64,
    pub sessions: u64,
    /// The calls of each model.
    pub models: BTreeMap<String, u64>,
    /// The calls of each active day, by days since 1970.
    pub days: BTreeMap<u64, u64>,
    /// The calls of each hour of the day.
    pub hours: [u64; 24],
}
pub async fn gather(client: &ClientPort, from: u64, until: u64) -> Result<Statistics> {
    let mut statistics = Statistics {
        fromUnixMs: from,
        untilUnixMs: until,
        ..Statistics::default()
    };
    let mut counted = BTreeSet::new();
    let mut after = None;
    loop {
        let mut input = json!({"fromUnixMs":from,"untilUnixMs":until,"limit":PAGE});
        if let Some(after) = after {
            input["afterSequence"] = json!(after);
        }
        let page: GatewayUsagePage = Wire::decode(
            &client
                .request(Command::Gateway(GatewayCommand {
                    operation: crate::Registry::GatewayOperation::UsageQuery,
                    input,
                }))
                .await?,
        )?;
        for item in &page.items {
            statistics.count(item, counted.insert(item.call.callId.clone()))?;
        }
        after = page.nextSequence;
        if after.is_none() {
            break;
        }
    }
    let sessions: Vec<SessionView> = Wire::decode(
        &client
            .request(Command::Session(SessionCommand::List))
            .await?,
    )?;
    for session in sessions {
        let created = OffsetDateTime::parse(
            &session.createdAt,
            &time::format_description::well_known::Rfc3339,
        )
        .map_err(|error| Failure::new("protocol.invalid", error.to_string()))?;
        let created = created.unix_timestamp_nanos() / 1_000_000;
        statistics.sessions += u64::from((i128::from(from)..i128::from(until)).contains(&created));
    }
    Ok(statistics)
}
/// The number of a usage quantity; amounts other than whole numbers are not token counts.
fn tokens(view: &GatewayAttemptView, metric: &str) -> Result<u64> {
    let Some(usage) = &view.attempt.usage else {
        return Ok(0);
    };
    let mut total = 0;
    for quantity in &usage.quantities {
        if quantity.metric == metric
            && quantity.unit == "token"
            && let Some(amount) = &quantity.quantity
        {
            total += amount.parse::<u64>().map_err(|error| {
                Failure::new("protocol.invalid", format!("Usage quantity: {error}"))
            })?;
        }
    }
    Ok(total)
}
/// The date of a day since 1970.
fn date(day: u64) -> String {
    let date = i64::try_from(day)
        .ok()
        .and_then(|day| OffsetDateTime::from_unix_timestamp(day * 86_400).ok());
    match date {
        Some(time) => time.date().to_string(),
        None => day.to_string(),
    }
}
/// The period of a calendar year, which ends now when the year has not.
pub fn year(number: i32, now: u64) -> Result<(u64, u64)> {
    let start = |year| {
        time::Date::from_calendar_date(year, time::Month::January, 1)
            .ok()
            .and_then(|date| u64::try_from(date.midnight().assume_utc().unix_timestamp()).ok())
            .map(|seconds| seconds * 1000)
            .ok_or_else(|| Failure::new("argument.year", format!("Year {number}")))
    };
    let (from, until) = (start(number)?, start(number + 1)?.min(now));
    if from >= until {
        return Err(Failure::new("argument.year", format!("Year {number}")));
    }
    Ok((from, until))
}
pub fn now() -> u64 {
    let elapsed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("The clock is past 1970");
    elapsed.as_millis() as u64
}
pub fn thisYear() -> i32 {
    OffsetDateTime::now_utc().year()
}

impl Statistics {
    fn count(&mut self, view: &GatewayAttemptView, first: bool) -> Result<()> {
        self.inputTokens += tokens(view, "input")?;
        self.outputTokens += tokens(view, "output")?;
        // A call that was tried again is one call.
        if first {
            self.calls += 1;
            let at = view.call.createdAtUnixMs;
            *self.days.entry(at / DAY).or_default() += 1;
            self.hours[(at % DAY / (DAY / 24)) as usize] += 1;
            if let Some(model) = &view.attempt.decision.target.model {
                *self.models.entry(model.clone()).or_default() += 1;
            }
        }
        Ok(())
    }
    /// The most days in a row with a call.
    fn streak(&self) -> u64 {
        let (mut longest, mut current, mut last) = (0, 0, None);
        for day in self.days.keys() {
            current = if last == day.checked_sub(1) && last.is_some() {
                current + 1
            } else {
                1
            };
            longest = longest.max(current);
            last = Some(*day);
        }
        longest
    }
    /// The day with the most calls; the first of equal ones.
    fn busiest(&self) -> Option<(u64, u64)> {
        let mut days = self.days.iter().map(|(day, calls)| (*day, *calls));
        let first = days.next()?;
        Some(days.fold(first, |best, day| if day.1 > best.1 { day } else { best }))
    }
    fn ranked(&self) -> Vec<(&String, u64)> {
        let mut models: Vec<_> = self
            .models
            .iter()
            .map(|(name, calls)| (name, *calls))
            .collect();
        models.sort_by(|a, b| b.1.cmp(&a.1));
        models
    }
    /// One column for each week and one row for each weekday, from Monday.
    fn calendar(&self) -> Vec<Row> {
        let first = self.fromUnixMs / DAY;
        let last = (self.untilUnixMs.saturating_sub(1)) / DAY;
        let most = self.busiest().map_or(1, |(_, calls)| calls);
        // 1 January 1970 was a Thursday, so day 4 is a Monday.
        let monday = first - (first + 3) % 7;
        (0..7)
            .map(|weekday| {
                (monday + weekday..=last)
                    .step_by(7)
                    .map(|day| {
                        if day < first {
                            return plain(" ");
                        }
                        match self.days.get(&day) {
                            None => dim("·"),
                            Some(calls) => {
                                let level = (calls * 4).div_ceil(most).clamp(1, 4) as usize;
                                span(["░", "▒", "▓", "█"][level - 1], Role::Accent)
                            }
                        }
                    })
                    .collect()
            })
            .collect()
    }
    pub fn text(&self, locale: &Locale) -> Text {
        let mut text = Text::default();
        let mut detail = Detail::default();
        detail
            .text(locale.t(M::StatisticsCalls), self.calls.to_string())
            .text(locale.t(M::StatisticsInput), self.inputTokens.to_string())
            .text(locale.t(M::StatisticsOutput), self.outputTokens.to_string())
            .text(locale.t(M::Sessions), self.sessions.to_string())
            .text(locale.t(M::StatisticsDays), self.days.len().to_string())
            .text(locale.t(M::StatisticsStreak), self.streak().to_string());
        if let Some((day, calls)) = self.busiest() {
            detail.text(
                locale.t(M::StatisticsBusiest),
                format!("{} · {calls}", date(day)),
            );
        }
        text.rows(detail.rows());
        text.blank();
        text.rows(self.calendar());
        if !self.models.is_empty() {
            text.blank();
            let mut table =
                Table::new([locale.t(M::StatisticsModel), locale.t(M::StatisticsCalls)]);
            for (name, calls) in self.ranked().into_iter().take(MODELS) {
                table.push(vec![vec![plain(name)], vec![plain(calls.to_string())]]);
            }
            text.rows(table.rows(None));
        }
        text
    }
    /// The story of the period, told line by line.
    pub fn review(&self, locale: &Locale, year: i32) -> Text {
        let mut text = Text::default();
        let year = year.to_string();
        text.row(vec![span("    ·    ✦        ·       ✧     ·", Role::Dim)]);
        text.row(vec![
            span("  ✧    ", Role::Dim),
            span(locale.t(M::ReviewTitle { year: &year }), Role::Accent),
            span("    ✦", Role::Dim),
        ]);
        text.row(vec![span("       ·       ✧     ·      ·", Role::Dim)]);
        text.blank();
        let Some((day, most)) = self.busiest() else {
            text.row(vec![plain(locale.t(M::ReviewEmpty))]);
            return text;
        };
        let mut tell = |line: String| {
            text.row(vec![plain(line)]);
            text.blank();
        };
        tell(locale.t(M::ReviewCalls {
            calls: &self.calls.to_string(),
            sessions: &self.sessions.to_string(),
        }));
        tell(locale.t(M::ReviewTokens {
            input: &self.inputTokens.to_string(),
            output: &self.outputTokens.to_string(),
        }));
        tell(locale.t(M::ReviewDays {
            days: &self.days.len().to_string(),
            streak: &self.streak().to_string(),
        }));
        tell(locale.t(M::ReviewBusiest {
            date: &date(day),
            calls: &most.to_string(),
        }));
        if let Some((hour, _)) = self
            .hours
            .iter()
            .enumerate()
            .rev()
            .max_by_key(|(_, calls)| **calls)
        {
            tell(locale.t(M::ReviewHour {
                hour: &format!("{hour:02}:00"),
            }));
        }
        if let Some((model, calls)) = self.ranked().first() {
            tell(locale.t(M::ReviewModel {
                model,
                calls: &calls.to_string(),
            }));
        }
        text.rows(self.calendar());
        text
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    fn statistics(days: &[(u64, u64)]) -> Statistics {
        Statistics {
            fromUnixMs: 4 * DAY,
            untilUnixMs: 25 * DAY,
            days: days.iter().copied().collect(),
            ..Statistics::default()
        }
    }
    #[test]
    fn streaksAndTheBusiestDayComeFromActiveDays() {
        let found = statistics(&[(5, 1), (6, 9), (7, 2), (10, 9), (11, 1)]);
        assert_eq!(found.streak(), 3);
        assert_eq!(found.busiest(), Some((6, 9)));
        assert_eq!(statistics(&[]).streak(), 0);
        assert_eq!(statistics(&[(0, 1)]).streak(), 1);
        assert_eq!(date(0), "1970-01-01");
    }
    #[test]
    fn calendarHasAColumnForEachWeek() {
        let rows = statistics(&[(4, 8), (12, 1)]).calendar();
        assert_eq!(rows.len(), 7);
        // Day 4 is a Monday; the period holds three weeks.
        let shown = |row: &Row| {
            row.iter()
                .map(|span| span.text.as_str())
                .collect::<String>()
        };
        assert_eq!(shown(&rows[0]), "█··");
        assert_eq!(shown(&rows[1]), "·░·");
    }
    #[test]
    fn aYearEndsNowAtTheLatest() {
        assert_eq!(year(1971, 400 * DAY).unwrap(), (365 * DAY, 400 * DAY));
        assert_eq!(year(1970, 400 * DAY).unwrap(), (0, 365 * DAY));
        assert!(year(1980, 400 * DAY).is_err());
    }
}
