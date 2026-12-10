//! UI projection of a previous request; no token estimation runs in the client.
use crate::{
    Locale,
    Messages::Message as M,
    Transport::{Failure, Result},
};
use ArmillaryProtocol::{ContextMeasurement, ValidateDocument};
use serde_json::Value;
/// Decodes an optional snapshot member or an event payload of the named
/// Protocol type: nothing when the snapshot does not carry it, a fault when
/// what it carries is not of that type.
pub(crate) fn admitted<T: serde::de::DeserializeOwned>(
    schema: &str,
    value: &Value,
) -> Result<Option<T>> {
    if value.is_null() {
        return Ok(None);
    }
    ValidateDocument(schema, value).map_err(|error| Failure::new("protocol.invalid", error))?;
    crate::Wire::decode(value).map(Some)
}
/// The text of a `ContextMeasurement`.
pub fn format(value: &Value, locale: &Locale) -> Result<Option<String>> {
    let Some(measurement) = admitted::<ContextMeasurement>("ContextMeasurement", value)? else {
        return Ok(None);
    };
    let source = locale.t(match measurement.source.as_str() {
        "vllmTokenize" => M::ContextSourceVllm,
        "vllmRender" => M::ContextSourceVllmRender,
        "vllmRenderLowerBound" => M::ContextSourceVllmLowerBound,
        "providerCount" => M::ContextSourceProvider,
        _ => M::ContextSourceEstimate,
    });
    let input = if measurement.source == "vllmRenderLowerBound" {
        format!("≥ {}", measurement.inputTokens)
    } else {
        measurement.inputTokens.to_string()
    };
    let detail = locale.t(M::ContextDetail {
        input: &input,
        // Only a candidate sequence reports its own output allowance.
        output: &measurement
            .sequenceOutputTokens
            .unwrap_or(measurement.reservedOutputTokens)
            .to_string(),
        limit: &measurement.effectiveContextTokens.to_string(),
        remaining: &measurement.remainingInputTokens.to_string(),
    });
    let detail = if measurement.sequenceOutputTokens.is_some() {
        format!(
            "{detail}\n{}",
            locale.t(M::ContextAggregate {
                tokens: &measurement.reservedOutputTokens.to_string()
            })
        )
    } else {
        detail
    };
    let detail = match &measurement.compaction {
        Some(compaction) => format!(
            "{detail}\n{}",
            locale.t(M::ContextCompaction {
                window: &crate::CompactionWindow::label(compaction.windowTokens),
                source: &locale.t(crate::CompactionWindow::sourceMessage(&compaction.source)),
                trigger: &crate::CompactionWindow::label(compaction.triggerTokens),
            })
        ),
        None => detail,
    };
    let blocked = if measurement.fits {
        String::new()
    } else {
        format!("\n{}", locale.t(M::ContextBlocked))
    };
    Ok(Some(format!(
        "{} · {source}\n{detail}{blocked}",
        locale.t(M::ContextLast)
    )))
}
pub fn draft(request: &ArmillaryProtocol::RunRequest) -> String {
    if let Some(compaction) = &request.compaction {
        // A compaction may carry no instructions.
        format!(
            "/compact{}",
            compaction
                .instructions
                .as_ref()
                .map(|instructions| format!(" {instructions}"))
                .unwrap_or_default()
        )
    } else {
        crate::Skills::draft(&request.input, request.skill.as_ref())
    }
}
/// The text of a `ContextCompaction`.
/// Input tokens before and after a checkpoint and the messages it kept.
pub fn compactionDetail(value: &Value, locale: &Locale) -> Result<String> {
    let checkpoint: ArmillaryProtocol::ContextCompaction = serde_json::from_value(value.clone())
        .map_err(|error| Failure::new("protocol.invalid", error.to_string()))?;
    Ok(locale.t(M::CompactDetail {
        before: &checkpoint.before.inputTokens.to_string(),
        after: &checkpoint.after.inputTokens.to_string(),
        retained: &checkpoint.retainedMessages.to_string(),
    }))
}
pub fn compaction(value: &Value, locale: &Locale) -> Result<Option<String>> {
    let Some(checkpoint) =
        admitted::<ArmillaryProtocol::ContextCompaction>("ContextCompaction", value)?
    else {
        return Ok(None);
    };
    let detail = locale.t(M::CompactDetail {
        before: &checkpoint.before.inputTokens.to_string(),
        after: &checkpoint.after.inputTokens.to_string(),
        retained: &checkpoint.retainedMessages.to_string(),
    });
    // Only a chunked compaction reports its chunks.
    let chunks = checkpoint
        .chunking
        .as_ref()
        .map(|chunking| {
            locale.t(M::ChunkedDetail {
                count: chunking.steps.len() as u64,
                bytes: &chunking.sourceBytes.to_string(),
                tokens: &checkpoint.summaryOutputTokens.to_string(),
            })
        })
        .map(|line| format!("{line}\n"))
        .unwrap_or_default();
    let chunks = match &checkpoint.summaryBinding {
        Some(binding) => format!(
            "{chunks}{}\n",
            locale.t(M::CompactSummaryModel { model: &binding.id })
        ),
        None => chunks,
    };
    Ok(Some(format!(
        "{}\n{detail}\n{chunks}{}\n{}",
        locale.t(match checkpoint.trigger.as_deref() {
            Some("automatic") => M::AutomaticCompactOrigin,
            Some("idle") => M::IdleCompactOrigin,
            _ => M::CompactDone,
        }),
        locale.t(M::CompactHistory),
        checkpoint.summary
    )))
}

#[cfg(test)]
mod Tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn candidateContextKeepsSequenceWindowAndTotalAllowanceDistinct() {
        let value = json!({"requestId":"r","binding":{"id":"b","revision":1},"source":"vllmRender","inputTokens":80,"reservedOutputTokens":468,"sequenceOutputTokens":234,"configuredContextTokens":350,"effectiveContextTokens":350,"remainingInputTokens":36,"fits":true});
        for language in ["en", "zh-Hans", "la"] {
            let locale = Locale::new(language);
            let rendered = format(&value, &locale).unwrap().unwrap();
            assert!(rendered.contains(&locale.t(M::ContextDetail {
                input: "80",
                output: "234",
                limit: "350",
                remaining: "36"
            })));
            assert!(rendered.contains(&locale.t(M::ContextAggregate { tokens: "468" })));
            assert!(!rendered.contains(&locale.t(M::ContextBlocked)));
        }
    }
    #[test]
    fn chunkedCheckpointRendersAndValidatesAfterReconnect() {
        let measurement = json!({"requestId":"r","binding":{"id":"b","revision":1},"source":"vllmTokenize","inputTokens":80,"reservedOutputTokens":20,"configuredContextTokens":100,"effectiveContextTokens":100,"remainingInputTokens":0,"fits":true});
        let checkpoint = json!({"id":"c","sessionId":"s","runId":"r","throughMessageId":"m","sourceDigest":"0".repeat(64),"summary":"saved summary","prompt":{"id":"p","revision":1},"promptDigest":"1".repeat(64),"before":measurement,"after":measurement,"summarizedMessages":3,"retainedMessages":1,"summaryOutputTokens":8,"chunking":{"sourceBytes":300,"sourceDigest":"2".repeat(64),"steps":[{"startByte":0,"endByte":150,"measurement":measurement,"outputTokens":4},{"startByte":150,"endByte":300,"measurement":measurement,"outputTokens":4}]}});
        for language in ["en", "zh-Hans", "la"] {
            let locale = Locale::new(language);
            let text = compaction(&checkpoint, &locale).unwrap().unwrap();
            assert!(text.contains(&locale.t(M::ChunkedDetail {
                count: 2,
                bytes: "300",
                tokens: "8"
            })));
            assert!(text.contains("saved summary"));
        }
        let mut snapshot = json!({"session":{"id":"s","state":"active","recipe":{"id":"r","revision":1},"workspaceId":"w","createdAt":"x","cursor":"2","lifetime":"persistent","activity":"idle"},"cursor":"2","messages":[],"runs":[],"approvals":[],"compaction":checkpoint});
        assert_eq!(
            crate::Transport::validateSnapshot(&snapshot, "s").unwrap(),
            2
        );
        snapshot["compaction"]["chunking"]["steps"][0]["outputTokens"] = json!(0);
        assert!(crate::Transport::validateSnapshot(&snapshot, "s").is_err());
    }
    #[test]
    fn allLocalesDistinguishEstimatesAndAbsence() {
        for (language, title) in [
            ("en", "Last request context"),
            ("zh-Hans", "上次请求的上下文"),
            ("la", "Contextus petitionis prioris"),
        ] {
            let locale = Locale::new(language);
            assert!(format(&Value::Null, &locale).unwrap().is_none());
            let mut measurement = json!({"requestId":"r","binding":{"id":"b","revision":1},"source":"vllmTokenize","inputTokens":80,"reservedOutputTokens":20,"configuredContextTokens":100,"effectiveContextTokens":100,"remainingInputTokens":0,"fits":true});
            let exact = format(&measurement, &locale).unwrap().unwrap();
            assert!(exact.contains(title));
            assert!(exact.contains("vLLM"));
            measurement["source"] = json!("utf8Estimate");
            measurement["fits"] = json!(false);
            let estimate = format(&measurement, &locale).unwrap().unwrap();
            assert!(estimate.contains("UTF-8"));
            assert!(estimate.contains(&locale.t(M::ContextBlocked)));
            measurement["source"] = json!("vllmRender");
            let rendered = format(&measurement, &locale).unwrap().unwrap();
            assert!(rendered.contains(&locale.t(M::ContextSourceVllmRender)));
            measurement["source"] = json!("vllmRenderLowerBound");
            measurement["inputTokens"] = json!(101);
            let lower = format(&measurement, &locale).unwrap().unwrap();
            assert!(lower.contains(&locale.t(M::ContextSourceVllmLowerBound)));
            assert!(lower.contains("≥ 101"));
            assert!(lower.contains(&locale.t(M::ContextBlocked)));
            measurement["fits"] = json!(true);
            assert_eq!(
                format(&measurement, &locale).unwrap_err().code,
                "protocol.invalid"
            );
        }
    }
}

/// The text of an `AutomaticCompactionState`.
pub fn automatic(value: &Value, locale: &Locale) -> Result<Option<String>> {
    let Some(state) =
        admitted::<ArmillaryProtocol::AutomaticCompactionState>("AutomaticCompactionState", value)?
    else {
        return Ok(None);
    };
    let attempt = state.lastAttempt;
    let status = locale.t(match attempt.state.as_str() {
        "started" => M::AutomaticCompactStarted,
        "committed" => M::AutomaticCompactCommitted,
        "failed" => M::AutomaticCompactFailed,
        "interrupted" => M::AutomaticCompactInterrupted,
        other => {
            return Err(Failure::new(
                "protocol.invalid",
                format!("Unknown automatic compaction state: {other}"),
            ));
        }
    });
    let detail = locale.t(M::AutomaticCompactDetail {
        input: &attempt.inputTokens.to_string(),
        threshold: &attempt.thresholdTokens.to_string(),
        reserved: &attempt.reservedOutputTokens.to_string(),
        charged: &attempt.chargedOutputTokens.to_string(),
        failures: &state.consecutiveFailures.to_string(),
    });
    Ok(Some(format!(
        "{} · {status}\n{detail}\n{}",
        locale.t(M::AutomaticCompact),
        locale.t(M::AutomaticCompactReset)
    )))
}

#[cfg(test)]
mod AutomaticTests {
    use super::*;
    use serde_json::json;
    #[test]
    fn automaticReconnectStateAndAllTranslationsValidateIdentity() {
        for language in ["en", "zh-Hans", "la"] {
            let locale = Locale::new(language);
            for state in ["started", "committed", "failed", "interrupted"] {
                let value = json!({"consecutiveFailures":3,"lastAttempt":{"id":"a","sessionId":"s","runId":"r","sourceDigest":"0".repeat(64),"state":state,"inputTokens":7000,"thresholdTokens":6000,"reservedOutputTokens":256,"chargedOutputTokens":256}});
                let text = automatic(&value, &locale).unwrap().unwrap();
                for number in ["7000", "6000", "256", "3"] {
                    assert!(text.contains(number));
                }
                let mut snapshot = json!({"session":{"id":"s","state":"active","recipe":{"id":"r","revision":1},"workspaceId":"w","createdAt":"x","cursor":"2","lifetime":"persistent","activity":"idle"},"cursor":"2","messages":[],"runs":[],"approvals":[],"automaticCompaction":value});
                assert_eq!(
                    crate::Transport::validateSnapshot(&snapshot, "s").unwrap(),
                    2
                );
                snapshot["automaticCompaction"]["lastAttempt"]["sessionId"] = json!("wrong");
                assert!(crate::Transport::validateSnapshot(&snapshot, "s").is_err());
            }
        }
    }
}

/// The text of a `MemoryContext`.
pub fn memory(value: &Value, locale: &Locale) -> Result<Option<String>> {
    let Some(context) = admitted::<ArmillaryProtocol::MemoryContext>("MemoryContext", value)?
    else {
        return Ok(None);
    };
    let mut lines = vec![
        locale.t(M::MemoryTitle),
        locale.t(M::MemoryFrozen {
            time: &context.loadedAt,
            run: &context.runId,
        }),
    ];
    for index in context.indexes {
        lines.push(locale.t(M::MemoryIndex {
            alias: &index.memory,
            space: &format!("{}@{}", index.space.id, index.space.revision),
            revision: &index.revision.to_string(),
            bytes: &index.sourceBytes.to_string(),
        }));
        if !index.exists {
            lines.push(locale.t(M::MemoryMissing));
        }
        if index.truncated {
            lines.push(locale.t(M::MemoryTruncated));
        }
        lines.push(format!(
            "{}: {}",
            locale.t(M::MemoryProvenance),
            index.sourceSha256
        ));
    }
    Ok(Some(lines.join("\n")))
}

#[cfg(test)]
mod MemoryTests {
    use super::*;
    use serde_json::json;
    #[test]
    fn recallReconnectOwnershipBoundsAndThreeLanguages() {
        let context = json!({"sessionId":"s","runId":"r","loadedAt":"now","indexes":[{"memory":"project","space":{"id":"notes","revision":1},"revision":2,"exists":true,"sourceSha256":"0".repeat(64),"loadedSha256":"1".repeat(64),"sourceBytes":300,"content":"partial","truncated":true}]});
        let mut snapshot = json!({"session":{"id":"s","state":"active","recipe":{"id":"agent","revision":1},"workspaceId":"w","createdAt":"now","cursor":"1","lifetime":"persistent","activity":"idle"},"cursor":"1","messages":[],"runs":[{"id":"r","sessionId":"s","state":"completed","createdAt":"now"}],"approvals":[],"memoryContext":context});
        crate::Transport::validateSnapshot(&snapshot, "s").unwrap();
        for language in ["en", "zh-Hans", "la"] {
            let locale = Locale::new(language);
            let text = memory(&context, &locale).unwrap().unwrap();
            assert!(text.contains("notes@1"));
            assert!(text.contains("300"));
            assert!(text.contains(&locale.t(M::MemoryTruncated)));
        }
        snapshot["memoryContext"]["runId"] = json!("foreign");
        assert!(crate::Transport::validateSnapshot(&snapshot, "s").is_err());
    }
}
