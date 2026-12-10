//! Human views only: quantities and money stay exact decimal strings. No totals
//! are inferred from a bounded page, cached tokens, or reservation history.
use super::*;

fn word(value: &Value, locale: &Locale) -> String {
    let Some(name) = value.as_str() else {
        return scalar(value, locale);
    };
    let key = match name {
        "prepared" => M::GatewayUsagePrepared,
        "dispatched" => M::GatewayUsageDispatchedState,
        "streaming" => M::GatewayUsageStreaming,
        "settled" => M::GatewayUsageSettledState,
        "cancelled" => M::GatewayUsageCancelled,
        "uncertain" => M::GatewayUsageUncertain,
        "notSent" => M::GatewayUsageNotSent,
        "providerRejected" => M::GatewayUsageRejected,
        "mayHaveExecuted" => M::GatewayUsageMayExecuted,
        "responseAccepted" => M::GatewayUsageAccepted,
        "reported" => M::GatewayUsageReported,
        "estimated" => M::GatewayUsageEstimated,
        "providerConfirmed" => M::GatewayUsageConfirmed,
        "partial" => M::GatewayUsagePartial,
        "unavailable" => M::GatewayUsageUnavailable,
        "healthy" => M::GatewayHealthHealthy,
        "degraded" => M::GatewayHealthDegraded,
        "open" => M::GatewayHealthOpen,
        "closed" => M::GatewayHealthClosed,
        "halfOpen" => M::GatewayHealthHalfOpen,
        "unknown" => M::GatewayMissing,
        _ => return scalar(value, locale),
    };
    locale.t(key)
}
fn scalar(value: &Value, locale: &Locale) -> String {
    match value {
        Value::Null => locale.t(M::GatewayMissing),
        Value::Bool(flag) => locale.t(if *flag {
            M::GatewayHealthYes
        } else {
            M::GatewayHealthNo
        }),
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Array(items) => items
            .iter()
            .map(|item| scalar(item, locale))
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(object) if object.contains_key("id") && object.contains_key("revision") => {
            format!(
                "{}@{}",
                scalar(&value["id"], locale),
                scalar(&value["revision"], locale)
            )
        }
        Value::Object(object) => object
            .values()
            .map(|item| scalar(item, locale))
            .collect::<Vec<_>>()
            .join(" / "),
    }
}
/// Shown for a price that names no model: it applies to every model of its instance.
const EVERY_MODEL: &str = "*";
/// A Unix millisecond time as RFC 3339; a time outside the calendar range is
/// shown as the number received.
fn timestamp(value: &Value, locale: &Locale) -> String {
    let Some(milliseconds) = value.as_u64() else {
        return locale.t(M::GatewayMissing);
    };
    time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(milliseconds) * 1_000_000)
        .ok()
        .and_then(|moment| {
            moment
                .format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .unwrap_or_else(|| format!("{milliseconds} ms (Unix)"))
}
use crate::present::{Detail, Text};

struct View<'a> {
    locale: &'a Locale,
    text: Text,
    detail: Detail,
}
impl View<'_> {
    fn flush(&mut self) {
        self.text.rows(std::mem::take(&mut self.detail).rows());
    }
    fn prose(&mut self, text: impl AsRef<str>) {
        self.flush();
        self.text
            .append(Text::lines(text.as_ref().trim_start_matches('\n')));
    }
    fn row(&mut self, label: M<'_>, value: impl AsRef<str>) {
        self.detail.text(self.locale.t(label), value);
    }
    fn field(&mut self, label: M<'_>, value: &Value) {
        self.row(label, scalar(value, self.locale));
    }
    fn heading(&mut self, label: M<'_>) {
        self.flush();
        self.text.heading(self.locale.t(label));
    }
    fn quantities(&mut self, value: &Value) {
        let Some(entries) = value["quantities"]
            .as_array()
            .filter(|entries| !entries.is_empty())
        else {
            self.prose(format!("\n{}", self.locale.t(M::GatewayMissing)));
            return;
        };
        for entry in entries {
            self.prose(format!(
                "\n  {}: {} {} · {}",
                scalar(&entry["metric"], self.locale),
                scalar(&entry["quantity"], self.locale),
                scalar(&entry["unit"], self.locale),
                word(&entry["provenance"], self.locale)
            ));
            if let Some(included) = entry.get("includedIn") {
                self.row(M::GatewayUsageIncluded, scalar(included, self.locale));
            }
        }
    }
    fn reservations(&mut self, value: &Value) {
        match value.as_array() {
            None => self.prose(format!("\n{}", self.locale.t(M::GatewayMissing))),
            Some(items) if items.is_empty() => {
                self.prose(format!("\n{}", self.locale.t(M::GatewayUsageNone)))
            }
            Some(items) => {
                for reservation in items {
                    self.prose(format!(
                        "\n  {} / {} / {}: {} {} {} · {}\n  {} → {}",
                        scalar(&reservation["id"], self.locale),
                        scalar(&reservation["quotaGroup"], self.locale),
                        scalar(&reservation["limitId"], self.locale),
                        scalar(&reservation["quantity"], self.locale),
                        scalar(&reservation["unit"], self.locale),
                        // Only money reservations name a currency.
                        crate::wire::optionalText(reservation, "currency"),
                        scalar(&reservation["metric"], self.locale),
                        timestamp(&reservation["periodStartUnixMs"], self.locale),
                        timestamp(&reservation["periodEndUnixMs"], self.locale)
                    ));
                }
            }
        }
    }
    fn attempt(&mut self, item: &Value) {
        let attempt = &item["attempt"];
        let call = &item["call"];
        let decision = &attempt["decision"];
        let accounting = &item["accounting"];
        self.heading(M::GatewayUsageAttempt);
        for (label, value) in [
            (M::GatewayUsageCall, &call["callId"]),
            (M::GatewayUsageAttempt, &attempt["attemptId"]),
            (M::GatewayUsageConsumer, &call["consumer"]),
            (M::GatewayUsagePurpose, &call["purpose"]),
            (M::GatewayUsageOwner, &call["owner"]),
        ] {
            self.field(label, value);
        }
        self.row(
            M::GatewayUsageState,
            format!(
                "{} · #{}",
                word(&attempt["state"], self.locale),
                scalar(&attempt["number"], self.locale)
            ),
        );
        self.row(
            M::GatewayUsageTarget,
            format!(
                "{} / {} / {}",
                scalar(&decision["target"]["instance"], self.locale),
                scalar(&decision["target"]["model"], self.locale),
                scalar(&decision["target"]["driver"], self.locale)
            ),
        );
        self.row(
            M::GatewayUsageRoute,
            format!(
                "{} / {}",
                scalar(&decision["route"], self.locale),
                scalar(&decision["policy"], self.locale)
            ),
        );
        self.row(
            M::GatewayUsageSelection,
            format!(
                "{} / {}",
                scalar(&decision["selectionId"], self.locale),
                scalar(&decision["selectionOrdinal"], self.locale)
            ),
        );
        self.row(
            M::GatewayUsageEvidence,
            word(&attempt["dispatchEvidence"], self.locale),
        );
        for (label, key) in [
            (M::GatewayUsageCreated, "createdAtUnixMs"),
            (M::GatewayUsageDispatched, "dispatchedAtUnixMs"),
            (M::GatewayUsageStream, "streamStartedAtUnixMs"),
            (M::GatewayUsageSettled, "settledAtUnixMs"),
        ] {
            self.row(label, timestamp(&attempt[key], self.locale));
        }
        self.row(
            M::GatewayUsageAccounting,
            self.locale.t(match accounting["pending"].as_bool() {
                Some(true) => M::GatewayUsagePending,
                Some(false) => M::GatewayUsageReconciled,
                None => M::GatewayMissing,
            }),
        );
        for issue in [&attempt["errorCode"], &accounting["issue"]] {
            if !issue.is_null() {
                self.field(M::GatewayUsageError, issue);
            }
        }
        self.heading(M::GatewayUsageQuantities);
        self.quantities(&attempt["usage"]);
        if !accounting["observedUsage"].is_null() {
            self.heading(M::GatewayUsageObserved);
            self.quantities(&accounting["observedUsage"]);
        }
        self.heading(M::GatewayUsageCosts);
        if let Some(costs) = attempt["costs"]
            .as_array()
            .filter(|costs| !costs.is_empty())
        {
            for cost in costs {
                self.prose(format!(
                    "\n  {} {} · {}",
                    scalar(&cost["amount"], self.locale),
                    scalar(&cost["currency"], self.locale),
                    word(&cost["provenance"], self.locale)
                ));
                self.row(
                    M::GatewayPrices,
                    if cost["prices"]
                        .as_array()
                        .is_none_or(|prices| prices.is_empty())
                    {
                        self.locale.t(M::GatewayMissing)
                    } else {
                        scalar(&cost["prices"], self.locale)
                    },
                );
                if let Some(lines) = cost["lines"].as_array() {
                    for line in lines {
                        self.prose(format!(
                            "\n  {} / {}: {} {} → {} {} ({}, {})",
                            scalar(&line["price"], self.locale),
                            scalar(&line["metric"], self.locale),
                            scalar(&line["quantity"], self.locale),
                            scalar(&line["unit"], self.locale),
                            scalar(&line["amount"], self.locale),
                            scalar(&cost["currency"], self.locale),
                            scalar(&line["rounding"], self.locale),
                            scalar(&line["precision"], self.locale)
                        ));
                    }
                }
                if let Some(missing) = cost.get("missingMetrics") {
                    self.field(M::GatewayUsageMissingMetrics, missing);
                }
            }
        } else {
            self.prose(format!("\n{}", self.locale.t(M::GatewayMissing)));
        }
        self.heading(M::GatewayUsagePrices);
        if let Some(prices) = attempt["priceSnapshot"]
            .as_array()
            .filter(|prices| !prices.is_empty())
        {
            for price in prices {
                self.prose(format!(
                    "\n  {} / {} / {} / {}: {} {} / {}\n  {} → {}",
                    scalar(price, self.locale),
                    scalar(&price["instance"], self.locale),
                    price["model"].as_str().unwrap_or(EVERY_MODEL),
                    scalar(&price["metric"], self.locale),
                    scalar(&price["pricePerUnit"], self.locale),
                    scalar(&price["currency"], self.locale),
                    scalar(&price["unit"], self.locale),
                    timestamp(&price["effectiveFromUnixMs"], self.locale),
                    if price["effectiveUntilUnixMs"].is_null() {
                        "∞".into()
                    } else {
                        timestamp(&price["effectiveUntilUnixMs"], self.locale)
                    }
                ));
            }
        } else {
            self.prose(format!("\n{}", self.locale.t(M::GatewayMissing)));
        }
        self.heading(M::GatewayUsageReservations);
        self.reservations(&attempt["reservations"]);
        self.heading(M::GatewayUsageUnresolved);
        self.reservations(&accounting["unresolvedReservations"]);
        for (label, key, fields) in [
            (
                M::GatewayUsageExecution,
                "executionBudget",
                &["accountId", "reservationId"][..],
            ),
            (
                M::GatewayUsageWorkflow,
                "workflowBudget",
                &["sessionId", "jobId", "stepId", "reservationId"][..],
            ),
        ] {
            let budget = &attempt[key];
            self.row(
                label,
                if budget.is_null() {
                    self.locale.t(M::GatewayUsageNotAttached)
                } else {
                    format!(
                        "{}: {} output_tokens",
                        fields
                            .iter()
                            .map(|field| scalar(&budget[*field], self.locale))
                            .collect::<Vec<_>>()
                            .join(" / "),
                        scalar(&budget["reservedOutputTokens"], self.locale)
                    )
                },
            );
        }
    }
}
pub(super) fn document(value: &Value, locale: &Locale) -> Option<Text> {
    let mut view = View {
        locale,
        text: Text::default(),
        detail: Detail::default(),
    };
    if value.get("health").is_some() && value.get("windowSeconds").is_some() {
        view.heading(M::GatewayHealth);
        view.field(M::Instance, &value["instance"]);
        view.row(M::GatewayStatus, word(&value["health"], locale));
        view.row(
            M::GatewayHealthObserved,
            timestamp(&value["observedAtUnixMs"], locale),
        );
        for (label, key) in [
            (M::GatewayHealthWindow, "windowSeconds"),
            (M::GatewayHealthSuccessful, "successful"),
            (M::GatewayHealthFailed, "failed"),
            (M::GatewayHealthInflight, "probeInFlight"),
        ] {
            view.field(label, &value[key]);
        }
        view.row(
            M::GatewayHealthCircuit,
            if value["circuitEnabled"] == false {
                locale.t(M::GatewayHealthDisabled)
            } else {
                word(&value["circuit"], locale)
            },
        );
        view.row(
            M::GatewayHealthCooldown,
            if value["cooldownUntilUnixMs"].is_null() {
                locale.t(M::GatewayUsageNone)
            } else {
                timestamp(&value["cooldownUntilUnixMs"], locale)
            },
        );
        view.row(
            M::GatewayHealthProbe,
            format!(
                "{} / {}",
                timestamp(&value["lastProbeAtUnixMs"], locale),
                scalar(&value["lastProbeOk"], locale)
            ),
        );
    } else {
        let items = value["items"].as_array().filter(|items| {
            items
                .first()
                .is_some_and(|item| item.get("attempt").is_some())
        })?;
        view.heading(M::GatewayUsage);
        for item in items {
            view.attempt(item);
        }
        if let Some(cursor) = value.get("nextSequence") {
            view.field(M::GatewayNext, cursor);
        }
    }
    view.flush();
    Some(view.text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trilingualViewsPreserveUnknownZeroPrecisionAndUnresolvedLiability() {
        let value: Value =
            serde_json::from_str(include_str!("../../../testdata/gateway-usage.json")).unwrap();
        // The same fixture is validated and rendered by the browser acceptance.
        let _: armillaryProtocol::GatewayUsagePage = serde_json::from_value(value.clone()).unwrap();
        for language in ["en", "zh-Hans", "la"] {
            let locale = Locale::new(language);
            let output = document(&value, &locale).unwrap().unstyled();
            for expected in [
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
                    output.contains(expected),
                    "{language}: {expected}\n{output}"
                );
            }
            assert!(output.contains(&format!(
                "output_tokens: {} token",
                locale.t(M::GatewayMissing)
            )));
            for label in [
                M::GatewayUsageReconciled,
                M::GatewayUsageUnresolved,
                M::GatewayUsageIncluded,
                M::GatewayUsageObserved,
            ] {
                assert!(output.contains(&locale.t(label)));
            }
            assert!(!output.contains("output_tokens: 0"));
            let health = json!({"instance":{"id":"accountA","revision":1},"health":"unknown","observedAtUnixMs":0,"circuit":"closed","circuitEnabled":false,"windowSeconds":60,"successful":0,"failed":0,"probeInFlight":false});
            let output = document(&health, &locale).unwrap().unstyled();
            assert!(output.contains(&locale.t(M::GatewayHealthDisabled)));
            assert!(output.contains(&format!(
                "{} / {}",
                locale.t(M::GatewayMissing),
                locale.t(M::GatewayMissing)
            )));
        }
    }
}
