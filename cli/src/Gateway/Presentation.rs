//! Human views only: quantities and money stay exact decimal strings. No totals
//! are inferred from a bounded page, cached tokens, or reservation history.
use super::*;

fn Word(Value: &Value, Locale: &Locale) -> String {
    let Some(Name) = Value.as_str() else {
        return Scalar(Value, Locale);
    };
    let Term = match Name {
        "Prepared" => M::GatewayUsagePrepared,
        "Dispatched" => M::GatewayUsageDispatchedState,
        "Streaming" => M::GatewayUsageStreaming,
        "Settled" => M::GatewayUsageSettledState,
        "Cancelled" => M::GatewayUsageCancelled,
        "Uncertain" => M::GatewayUsageUncertain,
        "NotSent" => M::GatewayUsageNotSent,
        "ProviderRejected" => M::GatewayUsageRejected,
        "MayHaveExecuted" => M::GatewayUsageMayExecuted,
        "ResponseAccepted" => M::GatewayUsageAccepted,
        "Reported" => M::GatewayUsageReported,
        "Estimated" => M::GatewayUsageEstimated,
        "ProviderConfirmed" => M::GatewayUsageConfirmed,
        "Partial" => M::GatewayUsagePartial,
        "Unavailable" => M::GatewayUsageUnavailable,
        "Healthy" => M::GatewayHealthHealthy,
        "Degraded" => M::GatewayHealthDegraded,
        "Open" => M::GatewayHealthOpen,
        "Closed" => M::GatewayHealthClosed,
        "HalfOpen" => M::GatewayHealthHalfOpen,
        "Unknown" => M::GatewayMissing,
        _ => return Scalar(Value, Locale),
    };
    Locale.T(Term)
}
/// An instance reference: `Name · Driver (ID@revision)` when its name is known.
fn Instance(Value: &Value, Locale: &Locale) -> String {
    match super::InstanceLabel(Value) {
        Some(Explicit) => Explicit,
        // Only named instances have a label.
        None => Scalar(Value, Locale),
    }
}
fn Scalar(Value: &Value, Locale: &Locale) -> String {
    match Value {
        Value::Null => Locale.T(M::GatewayMissing),
        Value::Bool(Flag) => Locale.T(if *Flag {
            M::GatewayHealthYes
        } else {
            M::GatewayHealthNo
        }),
        Value::String(Text) => Text.clone(),
        Value::Number(Number) => Number.to_string(),
        Value::Array(Items) => Items
            .iter()
            .map(|Item| Scalar(Item, Locale))
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(Object) if Object.contains_key("Id") && Object.contains_key("Revision") => {
            format!(
                "{}@{}",
                Scalar(&Value["Id"], Locale),
                Scalar(&Value["Revision"], Locale)
            )
        }
        Value::Object(Object) => Object
            .values()
            .map(|Item| Scalar(Item, Locale))
            .collect::<Vec<_>>()
            .join(" / "),
    }
}
/// Shown for a price that names no model: it applies to every model of its instance.
const EveryModel: &str = "*";
/// A Unix millisecond time as RFC 3339; a time outside the calendar range is
/// shown as the number received.
fn Timestamp(Value: &Value, Locale: &Locale) -> String {
    let Some(Milliseconds) = Value.as_u64() else {
        return Locale.T(M::GatewayMissing);
    };
    time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(Milliseconds) * 1_000_000)
        .ok()
        .and_then(|Moment| {
            Moment
                .format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .unwrap_or_else(|| format!("{Milliseconds} ms (Unix)"))
}
use crate::Present::{Detail, Text};

struct View<'a> {
    Locale: &'a Locale,
    Text: Text,
    Detail: Detail,
}
impl View<'_> {
    fn Flush(&mut self) {
        self.Text.Rows(std::mem::take(&mut self.Detail).Rows());
    }
    fn Prose(&mut self, Text: impl AsRef<str>) {
        self.Flush();
        self.Text
            .Append(Text::Lines(Text.as_ref().trim_start_matches('\n')));
    }
    fn Row(&mut self, Label: M<'_>, Value: impl AsRef<str>) {
        self.Detail.Text(self.Locale.T(Label), Value);
    }
    fn Field(&mut self, Label: M<'_>, Value: &Value) {
        self.Row(Label, Scalar(Value, self.Locale));
    }
    fn Heading(&mut self, Label: M<'_>) {
        self.Flush();
        self.Text.Heading(self.Locale.T(Label));
    }
    fn Quantities(&mut self, Value: &Value) {
        let Some(Entries) = Value["Quantities"]
            .as_array()
            .filter(|Entries| !Entries.is_empty())
        else {
            self.Prose(format!("\n{}", self.Locale.T(M::GatewayMissing)));
            return;
        };
        for Entry in Entries {
            self.Prose(format!(
                "\n  {}: {} {} · {}",
                Scalar(&Entry["Metric"], self.Locale),
                Scalar(&Entry["Quantity"], self.Locale),
                Scalar(&Entry["Unit"], self.Locale),
                Word(&Entry["Provenance"], self.Locale)
            ));
            if let Some(Included) = Entry.get("IncludedIn") {
                self.Row(M::GatewayUsageIncluded, Scalar(Included, self.Locale));
            }
        }
    }
    fn Reservations(&mut self, Value: &Value) {
        match Value.as_array() {
            None => self.Prose(format!("\n{}", self.Locale.T(M::GatewayMissing))),
            Some(Items) if Items.is_empty() => {
                self.Prose(format!("\n{}", self.Locale.T(M::GatewayUsageNone)))
            }
            Some(Items) => {
                for Reservation in Items {
                    self.Prose(format!(
                        "\n  {} / {} / {}: {} {} {} · {}\n  {} → {}",
                        Scalar(&Reservation["Id"], self.Locale),
                        Scalar(&Reservation["QuotaGroup"], self.Locale),
                        Scalar(&Reservation["LimitId"], self.Locale),
                        Scalar(&Reservation["Quantity"], self.Locale),
                        Scalar(&Reservation["Unit"], self.Locale),
                        // Only money reservations name a currency.
                        crate::Wire::OptionalText(Reservation, "Currency"),
                        Scalar(&Reservation["Metric"], self.Locale),
                        Timestamp(&Reservation["PeriodStartUnixMs"], self.Locale),
                        Timestamp(&Reservation["PeriodEndUnixMs"], self.Locale)
                    ));
                }
            }
        }
    }
    fn Attempt(&mut self, Item: &Value) {
        let Attempt = &Item["Attempt"];
        let Call = &Item["Call"];
        let Decision = &Attempt["Decision"];
        let Accounting = &Item["Accounting"];
        self.Heading(M::GatewayUsageAttempt);
        for (Label, Value) in [
            (M::GatewayUsageCall, &Call["CallId"]),
            (M::GatewayUsageAttempt, &Attempt["AttemptId"]),
            (M::GatewayUsageConsumer, &Call["Consumer"]),
            (M::GatewayUsagePurpose, &Call["Purpose"]),
            (M::GatewayUsageOwner, &Call["Owner"]),
        ] {
            self.Field(Label, Value);
        }
        self.Row(
            M::GatewayUsageState,
            format!(
                "{} · #{}",
                Word(&Attempt["State"], self.Locale),
                Scalar(&Attempt["Number"], self.Locale)
            ),
        );
        self.Row(
            M::GatewayUsageTarget,
            format!(
                "{} / {} / {}",
                Instance(&Decision["Target"]["Instance"], self.Locale),
                Scalar(&Decision["Target"]["Model"], self.Locale),
                crate::App::Configuration::DriverName(&Scalar(
                    &Decision["Target"]["Driver"],
                    self.Locale
                ))
            ),
        );
        self.Row(
            M::GatewayUsageRoute,
            format!(
                "{} / {}",
                Scalar(&Decision["Route"], self.Locale),
                Scalar(&Decision["Policy"], self.Locale)
            ),
        );
        self.Row(
            M::GatewayUsageSelection,
            format!(
                "{} / {}",
                Scalar(&Decision["SelectionId"], self.Locale),
                Scalar(&Decision["SelectionOrdinal"], self.Locale)
            ),
        );
        self.Row(
            M::GatewayUsageEvidence,
            Word(&Attempt["DispatchEvidence"], self.Locale),
        );
        for (Label, Term) in [
            (M::GatewayUsageCreated, "CreatedAtUnixMs"),
            (M::GatewayUsageDispatched, "DispatchedAtUnixMs"),
            (M::GatewayUsageStream, "StreamStartedAtUnixMs"),
            (M::GatewayUsageSettled, "SettledAtUnixMs"),
        ] {
            self.Row(Label, Timestamp(&Attempt[Term], self.Locale));
        }
        self.Row(
            M::GatewayUsageAccounting,
            self.Locale.T(match Accounting["Pending"].as_bool() {
                Some(true) => M::GatewayUsagePending,
                Some(false) => M::GatewayUsageReconciled,
                None => M::GatewayMissing,
            }),
        );
        for Issue in [&Attempt["ErrorCode"], &Accounting["Issue"]] {
            if !Issue.is_null() {
                self.Field(M::GatewayUsageError, Issue);
            }
        }
        self.Heading(M::GatewayUsageQuantities);
        self.Quantities(&Attempt["Usage"]);
        if !Accounting["ObservedUsage"].is_null() {
            self.Heading(M::GatewayUsageObserved);
            self.Quantities(&Accounting["ObservedUsage"]);
        }
        self.Heading(M::GatewayUsageCosts);
        if let Some(Costs) = Attempt["Costs"]
            .as_array()
            .filter(|Costs| !Costs.is_empty())
        {
            for Cost in Costs {
                self.Prose(format!(
                    "\n  {} {} · {}",
                    Scalar(&Cost["Amount"], self.Locale),
                    Scalar(&Cost["Currency"], self.Locale),
                    Word(&Cost["Provenance"], self.Locale)
                ));
                self.Row(
                    M::GatewayPrices,
                    if Cost["Prices"]
                        .as_array()
                        .is_none_or(|Prices| Prices.is_empty())
                    {
                        self.Locale.T(M::GatewayMissing)
                    } else {
                        Scalar(&Cost["Prices"], self.Locale)
                    },
                );
                if let Some(Lines) = Cost["Lines"].as_array() {
                    for Line in Lines {
                        self.Prose(format!(
                            "\n  {} / {}: {} {} → {} {} ({}, {})",
                            Scalar(&Line["Price"], self.Locale),
                            Scalar(&Line["Metric"], self.Locale),
                            Scalar(&Line["Quantity"], self.Locale),
                            Scalar(&Line["Unit"], self.Locale),
                            Scalar(&Line["Amount"], self.Locale),
                            Scalar(&Cost["Currency"], self.Locale),
                            Scalar(&Line["Rounding"], self.Locale),
                            Scalar(&Line["Precision"], self.Locale)
                        ));
                    }
                }
                if let Some(Missing) = Cost.get("MissingMetrics") {
                    self.Field(M::GatewayUsageMissingMetrics, Missing);
                }
            }
        } else {
            self.Prose(format!("\n{}", self.Locale.T(M::GatewayMissing)));
        }
        self.Heading(M::GatewayUsagePrices);
        if let Some(Prices) = Attempt["PriceSnapshot"]
            .as_array()
            .filter(|Prices| !Prices.is_empty())
        {
            for Price in Prices {
                self.Prose(format!(
                    "\n  {} / {} / {} / {}: {} {} / {}\n  {} → {}",
                    Scalar(Price, self.Locale),
                    Instance(&Price["Instance"], self.Locale),
                    Price["Model"].as_str().unwrap_or(EveryModel),
                    Scalar(&Price["Metric"], self.Locale),
                    Scalar(&Price["PricePerUnit"], self.Locale),
                    Scalar(&Price["Currency"], self.Locale),
                    Scalar(&Price["Unit"], self.Locale),
                    Timestamp(&Price["EffectiveFromUnixMs"], self.Locale),
                    if Price["EffectiveUntilUnixMs"].is_null() {
                        "∞".into()
                    } else {
                        Timestamp(&Price["EffectiveUntilUnixMs"], self.Locale)
                    }
                ));
            }
        } else {
            self.Prose(format!("\n{}", self.Locale.T(M::GatewayMissing)));
        }
        self.Heading(M::GatewayUsageReservations);
        self.Reservations(&Attempt["Reservations"]);
        self.Heading(M::GatewayUsageUnresolved);
        self.Reservations(&Accounting["UnresolvedReservations"]);
        for (Label, Term, Fields) in [
            (
                M::GatewayUsageExecution,
                "ExecutionBudget",
                &["AccountId", "ReservationId"][..],
            ),
            (
                M::GatewayUsageWorkflow,
                "WorkflowBudget",
                &["SessionId", "JobId", "StepId", "ReservationId"][..],
            ),
        ] {
            let Budget = &Attempt[Term];
            self.Row(
                Label,
                if Budget.is_null() {
                    self.Locale.T(M::GatewayUsageNotAttached)
                } else {
                    format!(
                        "{}: {} output_tokens",
                        Fields
                            .iter()
                            .map(|Field| Scalar(&Budget[*Field], self.Locale))
                            .collect::<Vec<_>>()
                            .join(" / "),
                        Scalar(&Budget["ReservedOutputTokens"], self.Locale)
                    )
                },
            );
        }
    }
}
pub(super) fn Document(Value: &Value, Locale: &Locale) -> Option<Text> {
    let mut View = View {
        Locale,
        Text: Text::default(),
        Detail: Detail::default(),
    };
    if Value.get("Health").is_some() && Value.get("WindowSeconds").is_some() {
        View.Heading(M::GatewayHealth);
        View.Row(M::Instance, Instance(&Value["Instance"], Locale));
        View.Row(M::GatewayStatus, Word(&Value["Health"], Locale));
        View.Row(
            M::GatewayHealthObserved,
            Timestamp(&Value["ObservedAtUnixMs"], Locale),
        );
        for (Label, Term) in [
            (M::GatewayHealthWindow, "WindowSeconds"),
            (M::GatewayHealthSuccessful, "Successful"),
            (M::GatewayHealthFailed, "Failed"),
            (M::GatewayHealthInflight, "ProbeInFlight"),
        ] {
            View.Field(Label, &Value[Term]);
        }
        View.Row(
            M::GatewayHealthCircuit,
            if Value["CircuitEnabled"] == false {
                Locale.T(M::GatewayHealthDisabled)
            } else {
                Word(&Value["Circuit"], Locale)
            },
        );
        View.Row(
            M::GatewayHealthCooldown,
            if Value["CooldownUntilUnixMs"].is_null() {
                Locale.T(M::GatewayUsageNone)
            } else {
                Timestamp(&Value["CooldownUntilUnixMs"], Locale)
            },
        );
        View.Row(
            M::GatewayHealthProbe,
            format!(
                "{} / {}",
                Timestamp(&Value["LastProbeAtUnixMs"], Locale),
                Scalar(&Value["LastProbeOk"], Locale)
            ),
        );
    } else {
        let Items = Value["Items"].as_array().filter(|Items| {
            Items
                .first()
                .is_some_and(|Item| Item.get("Attempt").is_some())
        })?;
        View.Heading(M::GatewayUsage);
        for Item in Items {
            View.Attempt(Item);
        }
        if let Some(Cursor) = Value.get("NextSequence") {
            View.Field(M::GatewayNext, Cursor);
        }
    }
    View.Flush();
    Some(View.Text)
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn TrilingualViewsPreserveUnknownZeroPrecisionAndUnresolvedLiability() {
        let Value: Value =
            serde_json::from_str(include_str!("../../../testdata/gateway-usage.json")).unwrap();
        // The same fixture is validated and rendered by the browser acceptance.
        let _: ArmillaryProtocol::GatewayUsagePage = serde_json::from_value(Value.clone()).unwrap();
        for Language in ["en", "zh-Hans", "la"] {
            let Locale = Locale::New(Language);
            let Output = Document(&Value, &Locale).unwrap().Unstyled();
            for Expected in [
                "accountA@1",
                "call-evidence",
                "0.000000000123456789",
                "0.000000000000000001",
                "9007199254740993.123456789",
                "USD",
                "EUR",
                "input_tokens: 0 token",
                "2026-11-09T00:00:00Z",
            ] {
                assert!(
                    Output.contains(Expected),
                    "{Language}: {Expected}\n{Output}"
                );
            }
            assert!(Output.contains(&format!(
                "output_tokens: {} token",
                Locale.T(M::GatewayMissing)
            )));
            for Label in [
                M::GatewayUsageReconciled,
                M::GatewayUsageUnresolved,
                M::GatewayUsageIncluded,
                M::GatewayUsageObserved,
            ] {
                assert!(Output.contains(&Locale.T(Label)));
            }
            assert!(!Output.contains("output_tokens: 0"));
            let Health = json!({"Instance":{"Id":"accountA","Revision":1},"Health":"Unknown","ObservedAtUnixMs":0,"Circuit":"Closed","CircuitEnabled":false,"WindowSeconds":60,"Successful":0,"Failed":0,"ProbeInFlight":false});
            let Output = Document(&Health, &Locale).unwrap().Unstyled();
            assert!(Output.contains(&Locale.T(M::GatewayHealthDisabled)));
            assert!(Output.contains(&format!(
                "{} / {}",
                Locale.T(M::GatewayMissing),
                Locale.T(M::GatewayMissing)
            )));
        }
    }
}
