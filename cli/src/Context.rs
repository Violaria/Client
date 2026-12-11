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
pub(crate) fn Admitted<T: serde::de::DeserializeOwned>(
    Schema: &str,
    Value: &Value,
) -> Result<Option<T>> {
    if Value.is_null() {
        return Ok(None);
    }
    ValidateDocument(Schema, Value).map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    crate::Wire::Decode(Value).map(Some)
}
/// The text of a `ContextMeasurement`.
pub fn Format(Value: &Value, Locale: &Locale) -> Result<Option<String>> {
    let Some(Measurement) = Admitted::<ContextMeasurement>("ContextMeasurement", Value)? else {
        return Ok(None);
    };
    let Source = Locale.T(match Measurement.Source.as_str() {
        "VllmTokenize" => M::ContextSourceVllm,
        "VllmRender" => M::ContextSourceVllmRender,
        "VllmRenderLowerBound" => M::ContextSourceVllmLowerBound,
        "ProviderCount" => M::ContextSourceProvider,
        _ => M::ContextSourceEstimate,
    });
    let Input = if Measurement.Source == "VllmRenderLowerBound" {
        format!("≥ {}", Measurement.InputTokens)
    } else {
        Measurement.InputTokens.to_string()
    };
    let Detail = Locale.T(M::ContextDetail {
        Input: &Input,
        // Only a candidate sequence reports its own output allowance.
        Output: &Measurement
            .SequenceOutputTokens
            .unwrap_or(Measurement.ReservedOutputTokens)
            .to_string(),
        Limit: &Measurement.EffectiveContextTokens.to_string(),
        Remaining: &Measurement.RemainingInputTokens.to_string(),
    });
    let Detail = if Measurement.SequenceOutputTokens.is_some() {
        format!(
            "{Detail}\n{}",
            Locale.T(M::ContextAggregate {
                Tokens: &Measurement.ReservedOutputTokens.to_string()
            })
        )
    } else {
        Detail
    };
    let Detail = match &Measurement.Compaction {
        Some(Compaction) => format!(
            "{Detail}\n{}",
            Locale.T(M::ContextCompaction {
                Window: &crate::CompactionWindow::Label(Compaction.WindowTokens),
                Source: &Locale.T(crate::CompactionWindow::SourceMessage(&Compaction.Source)),
                Trigger: &crate::CompactionWindow::Label(Compaction.TriggerTokens),
            })
        ),
        None => Detail,
    };
    let Blocked = if Measurement.Fits {
        String::new()
    } else {
        format!("\n{}", Locale.T(M::ContextBlocked))
    };
    Ok(Some(format!(
        "{} · {Source}\n{Detail}{Blocked}",
        Locale.T(M::ContextLast)
    )))
}
pub fn Draft(Request: &ArmillaryProtocol::RunRequest) -> String {
    if let Some(Compaction) = &Request.Compaction {
        // A compaction may carry no instructions.
        format!(
            "/compact{}",
            Compaction
                .Instructions
                .as_ref()
                .map(|Instructions| format!(" {Instructions}"))
                .unwrap_or_default()
        )
    } else {
        crate::Skills::Draft(&Request.Input, Request.Skill.as_ref())
    }
}
/// The text of a `ContextCompaction`.
/// Input tokens before and after a checkpoint and the messages it kept.
pub fn CompactionDetail(Value: &Value, Locale: &Locale) -> Result<String> {
    let Checkpoint: ArmillaryProtocol::ContextCompaction = serde_json::from_value(Value.clone())
        .map_err(|Error| Failure::New("Protocol.Invalid", Error.to_string()))?;
    Ok(Locale.T(M::CompactDetail {
        Before: &Checkpoint.Before.InputTokens.to_string(),
        After: &Checkpoint.After.InputTokens.to_string(),
        Retained: &Checkpoint.RetainedMessages.to_string(),
    }))
}
pub fn Compaction(Value: &Value, Locale: &Locale) -> Result<Option<String>> {
    let Some(Checkpoint) =
        Admitted::<ArmillaryProtocol::ContextCompaction>("ContextCompaction", Value)?
    else {
        return Ok(None);
    };
    let Detail = Locale.T(M::CompactDetail {
        Before: &Checkpoint.Before.InputTokens.to_string(),
        After: &Checkpoint.After.InputTokens.to_string(),
        Retained: &Checkpoint.RetainedMessages.to_string(),
    });
    // Only a chunked compaction reports its chunks.
    let Chunks = Checkpoint
        .Chunking
        .as_ref()
        .map(|Chunking| {
            Locale.T(M::ChunkedDetail {
                Count: Chunking.Steps.len() as u64,
                Bytes: &Chunking.SourceBytes.to_string(),
                Tokens: &Checkpoint.SummaryOutputTokens.to_string(),
            })
        })
        .map(|Line| format!("{Line}\n"))
        .unwrap_or_default();
    let Chunks = match &Checkpoint.SummaryBinding {
        Some(Binding) => format!(
            "{Chunks}{}\n",
            Locale.T(M::CompactSummaryModel { Model: &Binding.Id })
        ),
        None => Chunks,
    };
    Ok(Some(format!(
        "{}\n{Detail}\n{Chunks}{}\n{}",
        Locale.T(match Checkpoint.Trigger.as_deref() {
            Some("Automatic") => M::AutomaticCompactOrigin,
            Some("Idle") => M::IdleCompactOrigin,
            _ => M::CompactDone,
        }),
        Locale.T(M::CompactHistory),
        Checkpoint.Summary
    )))
}

#[cfg(test)]
mod Tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn CandidateContextKeepsSequenceWindowAndTotalAllowanceDistinct() {
        let Value = json!({"RequestId":"r","Binding":{"Id":"b","Revision":1},"Source":"VllmRender","InputTokens":80,"ReservedOutputTokens":468,"SequenceOutputTokens":234,"ConfiguredContextTokens":350,"EffectiveContextTokens":350,"RemainingInputTokens":36,"Fits":true});
        for Language in ["en", "zh-Hans", "la"] {
            let Locale = Locale::New(Language);
            let Rendered = Format(&Value, &Locale).unwrap().unwrap();
            assert!(Rendered.contains(&Locale.T(M::ContextDetail {
                Input: "80",
                Output: "234",
                Limit: "350",
                Remaining: "36"
            })));
            assert!(Rendered.contains(&Locale.T(M::ContextAggregate { Tokens: "468" })));
            assert!(!Rendered.contains(&Locale.T(M::ContextBlocked)));
        }
    }
    #[test]
    fn ChunkedCheckpointRendersAndValidatesAfterReconnect() {
        let Measurement = json!({"RequestId":"r","Binding":{"Id":"b","Revision":1},"Source":"VllmTokenize","InputTokens":80,"ReservedOutputTokens":20,"ConfiguredContextTokens":100,"EffectiveContextTokens":100,"RemainingInputTokens":0,"Fits":true});
        let Checkpoint = json!({"Id":"c","SessionId":"s","RunId":"r","ThroughMessageId":"m","SourceDigest":"0".repeat(64),"Summary":"saved summary","Prompt":{"Id":"p","Revision":1},"PromptDigest":"1".repeat(64),"Before":Measurement,"After":Measurement,"SummarizedMessages":3,"RetainedMessages":1,"SummaryOutputTokens":8,"Chunking":{"SourceBytes":300,"SourceDigest":"2".repeat(64),"Steps":[{"StartByte":0,"EndByte":150,"Measurement":Measurement,"OutputTokens":4},{"StartByte":150,"EndByte":300,"Measurement":Measurement,"OutputTokens":4}]}});
        for Language in ["en", "zh-Hans", "la"] {
            let Locale = Locale::New(Language);
            let Text = Compaction(&Checkpoint, &Locale).unwrap().unwrap();
            assert!(Text.contains(&Locale.T(M::ChunkedDetail {
                Count: 2,
                Bytes: "300",
                Tokens: "8"
            })));
            assert!(Text.contains("saved summary"));
        }
        let mut Snapshot = json!({"Session":{"Id":"s","State":"Active","Recipe":{"Id":"r","Revision":1},"WorkspaceId":"w","CreatedAt":"x","Cursor":"2","Lifetime":"Persistent","Activity":"Idle"},"Cursor":"2","Messages":[],"Runs":[],"Approvals":[],"Compaction":Checkpoint});
        assert_eq!(
            crate::Transport::ValidateSnapshot(&Snapshot, "s").unwrap(),
            2
        );
        Snapshot["Compaction"]["Chunking"]["Steps"][0]["OutputTokens"] = json!(0);
        assert!(crate::Transport::ValidateSnapshot(&Snapshot, "s").is_err());
    }
    #[test]
    fn AllLocalesDistinguishEstimatesAndAbsence() {
        for (Language, Title) in [
            ("en", "Last request context"),
            ("zh-Hans", "上次请求的上下文"),
            ("la", "Contextus petitionis prioris"),
        ] {
            let Locale = Locale::New(Language);
            assert!(Format(&Value::Null, &Locale).unwrap().is_none());
            let mut Measurement = json!({"RequestId":"r","Binding":{"Id":"b","Revision":1},"Source":"VllmTokenize","InputTokens":80,"ReservedOutputTokens":20,"ConfiguredContextTokens":100,"EffectiveContextTokens":100,"RemainingInputTokens":0,"Fits":true});
            let Exact = Format(&Measurement, &Locale).unwrap().unwrap();
            assert!(Exact.contains(Title));
            assert!(Exact.contains("vLLM"));
            Measurement["Source"] = json!("Utf8Estimate");
            Measurement["Fits"] = json!(false);
            let Estimate = Format(&Measurement, &Locale).unwrap().unwrap();
            assert!(Estimate.contains("UTF-8"));
            assert!(Estimate.contains(&Locale.T(M::ContextBlocked)));
            Measurement["Source"] = json!("VllmRender");
            let Rendered = Format(&Measurement, &Locale).unwrap().unwrap();
            assert!(Rendered.contains(&Locale.T(M::ContextSourceVllmRender)));
            Measurement["Source"] = json!("VllmRenderLowerBound");
            Measurement["InputTokens"] = json!(101);
            let Lower = Format(&Measurement, &Locale).unwrap().unwrap();
            assert!(Lower.contains(&Locale.T(M::ContextSourceVllmLowerBound)));
            assert!(Lower.contains("≥ 101"));
            assert!(Lower.contains(&Locale.T(M::ContextBlocked)));
            Measurement["Fits"] = json!(true);
            assert_eq!(
                Format(&Measurement, &Locale).unwrap_err().Code,
                "Protocol.Invalid"
            );
        }
    }
}

/// The text of an `AutomaticCompactionState`.
pub fn Automatic(Value: &Value, Locale: &Locale) -> Result<Option<String>> {
    let Some(State) =
        Admitted::<ArmillaryProtocol::AutomaticCompactionState>("AutomaticCompactionState", Value)?
    else {
        return Ok(None);
    };
    let Attempt = State.LastAttempt;
    let Status = Locale.T(match Attempt.State.as_str() {
        "Started" => M::AutomaticCompactStarted,
        "Committed" => M::AutomaticCompactCommitted,
        "Failed" => M::AutomaticCompactFailed,
        "Interrupted" => M::AutomaticCompactInterrupted,
        Other => {
            return Err(Failure::New(
                "Protocol.Invalid",
                format!("Unknown automatic compaction state: {Other}"),
            ));
        }
    });
    let Detail = Locale.T(M::AutomaticCompactDetail {
        Input: &Attempt.InputTokens.to_string(),
        Threshold: &Attempt.ThresholdTokens.to_string(),
        Reserved: &Attempt.ReservedOutputTokens.to_string(),
        Charged: &Attempt.ChargedOutputTokens.to_string(),
        Failures: &State.ConsecutiveFailures.to_string(),
    });
    Ok(Some(format!(
        "{} · {Status}\n{Detail}\n{}",
        Locale.T(M::AutomaticCompact),
        Locale.T(M::AutomaticCompactReset)
    )))
}

#[cfg(test)]
mod AutomaticTests {
    use super::*;
    use serde_json::json;
    #[test]
    fn AutomaticReconnectStateAndAllTranslationsValidateIdentity() {
        for Language in ["en", "zh-Hans", "la"] {
            let Locale = Locale::New(Language);
            for State in ["Started", "Committed", "Failed", "Interrupted"] {
                let Value = json!({"ConsecutiveFailures":3,"LastAttempt":{"Id":"a","SessionId":"s","RunId":"r","SourceDigest":"0".repeat(64),"State":State,"InputTokens":7000,"ThresholdTokens":6000,"ReservedOutputTokens":256,"ChargedOutputTokens":256}});
                let Text = Automatic(&Value, &Locale).unwrap().unwrap();
                for Number in ["7000", "6000", "256", "3"] {
                    assert!(Text.contains(Number));
                }
                let mut Snapshot = json!({"Session":{"Id":"s","State":"Active","Recipe":{"Id":"r","Revision":1},"WorkspaceId":"w","CreatedAt":"x","Cursor":"2","Lifetime":"Persistent","Activity":"Idle"},"Cursor":"2","Messages":[],"Runs":[],"Approvals":[],"AutomaticCompaction":Value});
                assert_eq!(
                    crate::Transport::ValidateSnapshot(&Snapshot, "s").unwrap(),
                    2
                );
                Snapshot["AutomaticCompaction"]["LastAttempt"]["SessionId"] = json!("wrong");
                assert!(crate::Transport::ValidateSnapshot(&Snapshot, "s").is_err());
            }
        }
    }
}

/// The text of a `MemoryContext`.
pub fn Memory(Value: &Value, Locale: &Locale) -> Result<Option<String>> {
    let Some(Context) = Admitted::<ArmillaryProtocol::MemoryContext>("MemoryContext", Value)?
    else {
        return Ok(None);
    };
    let mut Lines = vec![
        Locale.T(M::MemoryTitle),
        Locale.T(M::MemoryFrozen {
            Time: &Context.LoadedAt,
            Run: &Context.RunId,
        }),
    ];
    for Index in Context.Indexes {
        Lines.push(Locale.T(M::MemoryIndex {
            Alias: &Index.Memory,
            Space: &format!("{}@{}", Index.Space.Id, Index.Space.Revision),
            Revision: &Index.Revision.to_string(),
            Bytes: &Index.SourceBytes.to_string(),
        }));
        if !Index.Exists {
            Lines.push(Locale.T(M::MemoryMissing));
        }
        if Index.Truncated {
            Lines.push(Locale.T(M::MemoryTruncated));
        }
        Lines.push(format!(
            "{}: {}",
            Locale.T(M::MemoryProvenance),
            Index.SourceSha256
        ));
    }
    Ok(Some(Lines.join("\n")))
}

#[cfg(test)]
mod MemoryTests {
    use super::*;
    use serde_json::json;
    #[test]
    fn RecallReconnectOwnershipBoundsAndThreeLanguages() {
        let Context = json!({"SessionId":"s","RunId":"r","LoadedAt":"now","Indexes":[{"Memory":"Project","Space":{"Id":"notes","Revision":1},"Revision":2,"Exists":true,"SourceSha256":"0".repeat(64),"LoadedSha256":"1".repeat(64),"SourceBytes":300,"Content":"Partial","Truncated":true}]});
        let mut Snapshot = json!({"Session":{"Id":"s","State":"Active","Recipe":{"Id":"Agent","Revision":1},"WorkspaceId":"w","CreatedAt":"now","Cursor":"1","Lifetime":"Persistent","Activity":"Idle"},"Cursor":"1","Messages":[],"Runs":[{"Id":"r","SessionId":"s","State":"Completed","CreatedAt":"now"}],"Approvals":[],"MemoryContext":Context});
        crate::Transport::ValidateSnapshot(&Snapshot, "s").unwrap();
        for Language in ["en", "zh-Hans", "la"] {
            let Locale = Locale::New(Language);
            let Text = Memory(&Context, &Locale).unwrap().unwrap();
            assert!(Text.contains("notes@1"));
            assert!(Text.contains("300"));
            assert!(Text.contains(&Locale.T(M::MemoryTruncated)));
        }
        Snapshot["MemoryContext"]["RunId"] = json!("foreign");
        assert!(crate::Transport::ValidateSnapshot(&Snapshot, "s").is_err());
    }
}
