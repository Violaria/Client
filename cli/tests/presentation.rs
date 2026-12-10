//! A response that lacks a field its schema requires is a protocol fault in
//! every presentation; none of them shows an empty value in its place.
use armillaryCli::{
    Locale, activity, agents, candidates, composition, context, crons, effects, inputs, mcp,
    skills, sourceMemory, transport::Failure,
};
use serde_json::{Value, json};

type Present = fn(&Value, &Locale) -> Result<String, Failure>;

fn digest(character: &str) -> String {
    character.repeat(64)
}
fn filePreview() -> Value {
    json!({"kind":"fileChange","digest":digest("a"),"fileChange":{"path":"a.txt","operation":"write","beforeVersion":digest("b"),"beforeSha256":digest("b"),"afterSha256":digest("c"),"beforeSize":"0","afterSize":"1","diff":"+a"}})
}
fn jobSummary() -> Value {
    json!({"id":"job","sessionId":"s","runId":"r","callId":"c","kind":"exec","state":"running","createdAt":"now","updatedAt":"now","outputCursor":"0","outputTruncated":false,"cancelRequested":false})
}
fn waitingJob() -> Value {
    json!({"id":"job","sessionId":"s","runId":"r","callId":"c","kind":"exec","state":"queued","createdAt":"now","updatedAt":"now","outputCursor":"0","outputTruncated":false,"cancelRequested":false,"admission":{"waitingFor":"workspace","since":"2026-12-04T10:05:30.120Z","holder":"job","holderJobId":"earlier"}})
}
fn jobView() -> Value {
    json!({"summary":jobSummary(),"preview":{"kind":"job","digest":digest("a"),"job":{"kind":"exec","executorDigest":"e","sideEffect":"none","input":{},"prepared":{},"timeoutSeconds":1,"outputLimitBytes":1}},"workflowSteps":[{"nodeId":"node","attempt":1,"state":"completed","input":{},"startedAt":"now","updatedAt":"now"}],"workflowWaits":[{"stepPath":"gate","kind":"signal","state":"waiting","deadlineUnixMs":1000}],"workflowIterations":[{"loopPath":"loop","iteration":0,"state":"completed","inputDigest":digest("a"),"updatedAt":"now"}]})
}
fn approval() -> Value {
    json!({"id":"approval","sessionId":"s","runId":"r","call":{"id":"call","name":"Write","arguments":{}},"status":"pending","preview":filePreview(),"workflow":{"jobId":"job","stepPath":"batch/0/agent","attempt":1}})
}
fn activityPage() -> Value {
    json!({"items":[{"sequence":"1","id":"call","stepPath":"batch/0/agent","attempt":1,"kind":"tool","state":"waitingApproval","request":{},"startedAt":"now","updatedAt":"now","preview":filePreview(),"approval":approval()}],"nextCursor":"1","complete":true})
}
fn input() -> Value {
    json!({"id":"input","sessionId":"s","request":{"input":"hello","priority":"next"},"state":"pending","createdAt":"now"})
}
fn cron() -> Value {
    json!({"id":"cron","sessionId":"s","request":{"cron":"0 9 * * *","prompt":"report","timezone":"UTC"},"state":"scheduled","recurring":true,"durable":true,"fold":"first","expiresAtUnixMs":0,"createdAtUnixMs":0,"timezoneDatabaseVersion":"2026a"})
}
fn agent() -> Value {
    json!({"identity":{"id":"agent","sessionId":"s","alias":"helper","definition":{"id":"helper","revision":1},"depth":1,"context":{},"createdAt":"now"},"execution":{"id":"execution","agentId":"agent","sessionId":"s","origin":{"kind":"user"},"state":"running","mode":"foreground","budget":{"maxOutputTokens":100,"maxTurns":4},"usage":{"turns":1,"ownTokens":1,"delegatedTokens":2,"reservedTokens":3},"createdAt":"now","deadlineAt":"later","updatedAt":"now"}})
}
fn selection() -> Value {
    json!({"selection":{"sequence":1,"attemptId":"attempt","resultId":"result","resultDigest":digest("a"),"owner":{"kind":"run","sessionId":"s","runId":"r"},"policy":{"kind":"manual"}},"candidates":[{"id":"choice","index":0,"blocks":[]}],"outputTokens":1})
}
fn generation() -> Value {
    json!({"items":[{"id":"generation","space":{"authority":"local","spaceId":"notes"},"configurationDigest":digest("a"),"state":"ready","watermark":1,"sourceCount":2,"preparedSources":2,"chunkCount":3,"writtenChunks":3,"attempt":1,"leaseEpoch":1}]})
}
fn sourceVersion() -> Value {
    json!({"source":{"space":{"authority":"local","spaceId":"notes"},"sourceId":"note","revision":1},"state":"active","actor":"user","provenance":{},"mediaType":"text/plain","bytes":12})
}
fn skillSnapshot() -> Value {
    json!({"configSnapshot":{"skillDefinitions":{"review":{"id":"review","revision":1,"description":"Review a change","content":"Review"}}}})
}
fn capabilities() -> Value {
    json!({"sessionId":"s","bindings":{"search":{"binding":{"id":"binding","revision":1,"capability":{"id":"webSearch","revision":1},"instance":{"id":"instance","revision":1},"parameters":{},"timeoutSeconds":30,"maxOutputBytes":1024},"capability":{"id":"webSearch","version":"1","inputSchema":{},"outputSchema":{},"parametersSchema":{},"streaming":false,"sideEffect":"none","revision":1},"instance":{"id":"instance","revision":1,"driver":"braveWeb","endpoint":"https://search.invalid","resourceGroup":"default","maxConcurrency":1,"parameters":{}},"driverDigest":digest("d")}}})
}
/// Each presentation with a value it accepts and the required fields whose
/// absence it must refuse.
fn cases() -> Vec<(&'static str, Present, Value, Vec<&'static str>)> {
    vec![
        (
            "effects::preview",
            |value, locale| effects::preview(value, locale).map(Option::unwrap_or_default),
            filePreview(),
            vec!["/digest", "/fileChange/path", "/fileChange/diff"],
        ),
        (
            "effects::receipt",
            |value, locale| effects::receipt(value, locale).map(Option::unwrap_or_default),
            json!({"kind":"fileChange","fileChange":{"preview":filePreview(),"afterVersion":digest("c"),"outcome":"applied"}}),
            vec!["/fileChange/afterVersion", "/fileChange/preview"],
        ),
        (
            "effects::job",
            effects::job,
            jobView(),
            vec![
                "/summary/id",
                "/summary/state",
                "/summary/outputCursor",
                "/workflowSteps/0/nodeId",
                "/workflowSteps/0/state",
                "/workflowWaits/0/stepPath",
                "/workflowIterations/0/state",
            ],
        ),
        (
            "effects::jobLine",
            effects::jobLine,
            jobSummary(),
            vec!["/id", "/kind", "/state"],
        ),
        (
            "effects::jobLine admission",
            effects::jobLine,
            waitingJob(),
            vec![
                "/admission/waitingFor",
                "/admission/since",
                "/admission/holderJobId",
            ],
        ),
        (
            "effects::jobOutput",
            effects::jobOutput,
            json!({"jobId":"job","nextCursor":"1","entries":[{"sequence":"1","stream":"stdout","text":"a"}],"hasMore":false,"complete":true,"truncated":false}),
            vec!["/entries/0/stream", "/entries/0/text", "/complete"],
        ),
        (
            "effects::workflowScope",
            effects::workflowScope,
            approval(),
            vec!["/workflow/jobId", "/workflow/stepPath", "/workflow/attempt"],
        ),
        (
            "activity::render",
            activity::render,
            activityPage(),
            vec![
                "/items",
                "/nextCursor",
                "/items/0/sequence",
                "/items/0/stepPath",
                "/items/0/state",
                "/items/0/approval/status",
            ],
        ),
        (
            "inputs::format",
            inputs::format,
            json!({"pending":[input()],"recent":[]}),
            vec![
                "/pending/0/id",
                "/pending/0/state",
                "/pending/0/request/input",
                "/pending/0/request/priority",
            ],
        ),
        (
            "crons::format",
            crons::format,
            json!({"items":[cron()],"recent":[]}),
            vec![
                "/items/0/id",
                "/items/0/state",
                "/items/0/request/cron",
                "/items/0/request/timezone",
                "/items/0/request/prompt",
            ],
        ),
        (
            "crons::format fires",
            crons::format,
            json!({"items":[{"id":"fire","sessionId":"s","taskId":"cron","nominalUnixMs":0,"acceptedAtUnixMs":0,"inputId":"input","cursor":"1"}]}),
            vec!["/items/0/id", "/items/0/inputId"],
        ),
        (
            "agents::format",
            agents::format,
            json!({"items":[agent()]}),
            vec![
                "/items/0/identity/alias",
                "/items/0/identity/id",
                "/items/0/execution/id",
                "/items/0/execution/state",
                "/items/0/execution/deadlineAt",
                "/items/0/execution/usage/ownTokens",
            ],
        ),
        (
            "candidates::terminalFormat",
            candidates::terminalFormat,
            selection(),
            vec![
                "/selection/attemptId",
                "/selection/resultDigest",
                "/candidates/0/id",
            ],
        ),
        (
            "composition::format",
            composition::format,
            capabilities(),
            vec![
                "/bindings/search/binding/id",
                "/bindings/search/instance/driver",
                "/bindings/search/capability",
            ],
        ),
        (
            "mcp::format",
            mcp::format,
            json!({"serverId":"server","protocolVersion":"2025-06-18","tools":[{"name":"tool","digest":digest("a"),"descriptor":{}}]}),
            vec!["/protocolVersion", "/tools/0/name", "/tools/0/digest"],
        ),
        (
            "sourceMemory::format generation",
            sourceMemory::format,
            generation(),
            vec!["/items/0/state"],
        ),
        (
            "sourceMemory::format version",
            sourceMemory::format,
            sourceVersion(),
            vec!["/source/sourceId", "/state"],
        ),
        (
            "skills::format",
            |value, locale| skills::format(Some(value), locale),
            skillSnapshot(),
            vec![
                "/configSnapshot/skillDefinitions/review/id",
                "/configSnapshot/skillDefinitions/review/description",
            ],
        ),
    ]
}
/// `value` without the member `pointer` names.
fn without(value: &Value, pointer: &str) -> Value {
    let (parent, member) = pointer.rsplit_once('/').unwrap();
    let mut changed = value.clone();
    let removed = match changed.pointer_mut(parent).unwrap() {
        Value::Object(object) => object.remove(member).is_some(),
        _ => false,
    };
    assert!(removed, "{pointer} is not a member of the fixture");
    changed
}
#[test]
fn presentationsRefuseResponsesWithoutTheirRequiredFields() {
    for language in ["en", "zh-Hans", "la"] {
        let locale = Locale::new(language);
        for (name, present, value, required) in cases() {
            let shown = present(&value, &locale);
            assert!(shown.is_ok(), "{name}: {:?}", shown.err());
            for pointer in required {
                let fault = present(&without(&value, pointer), &locale)
                    .err()
                    .unwrap_or_else(|| panic!("{name} accepted a value without {pointer}"));
                assert_eq!(fault.code, "protocol.invalid", "{name} {pointer}");
            }
        }
    }
}
#[test]
fn optionalFieldsAreShownAsAbsentRatherThanRefused() {
    let locale = Locale::new("en");
    for (present, value, optional) in [
        (effects::job as Present, jobView(), "/workflowWaits"),
        (effects::workflowScope, approval(), "/workflow"),
        (activity::render, activityPage(), "/items/0/approval"),
        (activity::render, activityPage(), "/items/0/preview"),
        (
            agents::format,
            json!({"items":[agent()]}),
            "/items/0/execution",
        ),
    ] {
        present(&without(&value, optional), &locale).unwrap();
    }
    assert_eq!(effects::preview(&Value::Null, &locale).unwrap(), None);
    assert_eq!(effects::receipt(&Value::Null, &locale).unwrap(), None);
}
#[test]
fn eventPayloadsAndSnapshotMembersOfAnotherShapeAreFaultsAndAbsentOnesAreNothing() {
    let locale = Locale::new("en");
    let malformed = json!({"sessionId":"s"});
    for decode in [
        context::format,
        context::compaction,
        context::automatic,
        context::memory,
        sourceMemory::context,
    ] {
        assert_eq!(decode(&Value::Null, &locale).unwrap(), None);
        assert_eq!(
            decode(&malformed, &locale).unwrap_err().code,
            "protocol.invalid"
        );
    }
}
#[test]
fn aQueuedJobShowsWhyItWaitsAndOnlyNamesAJobOfItsOwnSession() {
    for language in ["en", "zh-Hans", "la"] {
        let locale = Locale::new(language);
        let line = effects::jobLine(&waitingJob(), &locale).unwrap();
        assert!(
            line.contains("earlier") && line.contains("2026-12-04 10:05 UTC"),
            "{line}"
        );
        let mut other = waitingJob();
        other["admission"] = json!({"waitingFor":"workspace","since":"2026-12-04T10:05:30Z","holder":"otherSession"});
        let line = effects::jobLine(&other, &locale).unwrap();
        assert!(
            !line.contains("earlier") && line.contains("2026-12-04 10:05 UTC"),
            "{line}"
        );
        let detail = effects::job(
            &json!({"summary":waitingJob(),"preview":jobView()["preview"]}),
            &locale,
        )
        .unwrap();
        assert!(detail.contains("earlier"), "{detail}");
        assert!(
            !effects::jobLine(&jobSummary(), &locale)
                .unwrap()
                .contains("UTC")
        );
        let mut malformed = waitingJob();
        malformed["admission"]["since"] = json!("yesterday");
        assert_eq!(
            effects::jobLine(&malformed, &locale).unwrap_err().code,
            "protocol.invalid"
        );
    }
}

#[test]
fn aWorktreeLineShowsItsBranchHolderAndWhatRemovalWouldDiscard() {
    use armillaryProtocol::{WorktreeChanges, WorktreeState, WorktreeView};
    let view = WorktreeView {
        id: "w1".into(),
        workspaceId: "work".into(),
        name: "feature".into(),
        branch: "armillary/feature".into(),
        baseCommit: "a".repeat(40),
        path: "/data/worktrees/work/feature".into(),
        state: WorktreeState::Ready,
        createdAt: "2026-12-05T10:00:00Z".into(),
        updatedAt: "2026-12-05T10:00:00Z".into(),
        sessionId: Some("s1".into()),
        changes: Some(WorktreeChanges {
            files: 3,
            commits: 2,
        }),
        error: None,
    };
    for language in ["en", "zh-Hans", "la"] {
        let locale = Locale::new(language);
        let line = armillaryCli::worktrees::line(&locale, &view);
        for part in ["w1", "feature", "armillary/feature", "s1", "3", "2"] {
            assert!(line.contains(part), "{line}");
        }
        let unknown = WorktreeView {
            sessionId: None,
            changes: None,
            ..view.clone()
        };
        assert_ne!(armillaryCli::worktrees::line(&locale, &unknown), line);
        // A removed worktree shows no holder or changes.
        let removed = WorktreeView {
            state: WorktreeState::Removed,
            ..view.clone()
        };
        assert!(!armillaryCli::worktrees::line(&locale, &removed).contains("s1"));
    }
}

#[test]
fn sharedResourceListsStayAlignedAndKeepEvidenceAndDraftDocuments() {
    use armillaryCli::{present, views::resources};
    for language in ["en", "zh-Hans", "la"] {
        let locale = Locale::new(language);
        let research = armillaryCli::research::View {
            kind: armillaryCli::research::ViewKind::Providers,
            value: json!({"providers":[{"id":"searxng","parametersSchema":{"type":"object"}}],"egressRefs":["fixture"],"sessionToolsAvailable":true}),
        };
        let fixture = skillSnapshot();
        let tables = [
            resources::agents(&json!({"items":[agent()]}), &locale, Some(56)),
            resources::crons(&json!({"items":[cron()]}), &locale, Some(56)),
            resources::candidates(&selection(), &locale, Some(56)),
            resources::composition(&capabilities(), &locale, Some(56)),
            resources::research(&research, &locale, Some(56)),
            resources::mcp(
                &json!({"serverId":"server","protocolVersion":"2025-06-18","tools":[{"name":"tool","digest":digest("a"),"descriptor":{"description":"read-only tool"}}]}),
                &locale,
                Some(56),
            ),
            resources::skills(Some(&fixture), &locale, Some(56)),
            resources::sourceMemory(&json!({"items":[sourceVersion()]}), &locale, Some(56)),
            armillaryCli::gateway::document(
                &json!({"items":[{"call":{"callId":"call-1"},"attempt":{"attemptId":"attempt-1","state":"settled","decision":{"target":{"model":"gateway-model"}}}}]}),
                &locale,
                Some(56),
            ),
        ];
        for table in tables {
            let table = table.unwrap();
            assert!(
                (1..=56).contains(&table.tableWidth()),
                "{}",
                table.unstyled()
            );
            assert!(table.reflow(56).iter().all(|row| present::width(row) <= 56));
        }
        let configuration = json!({"kind":"bindings","configuration":{"id":"example","nativeFields":{"off":false,"unicode":"星"}}});
        let shown = resources::draft(&configuration, &locale, Some(20))
            .unwrap()
            .unstyled();
        assert!(shown.contains(r#""off": false"#) && shown.contains(r#""unicode": "星""#));
    }
}
