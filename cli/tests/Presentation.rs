//! A response that lacks a field its schema requires is a protocol fault in
//! every presentation; none of them shows an empty value in its place.
use ArmillaryCli::{
    Activity, Agents, Candidates, Composition, Context, Crons, Effects, Inputs, Locale, Mcp,
    Skills, SourceMemory, Transport::Failure,
};
use serde_json::{Value, json};

type Present = fn(&Value, &Locale) -> Result<String, Failure>;

fn Digest(Character: &str) -> String {
    Character.repeat(64)
}
fn FilePreview() -> Value {
    json!({"Kind":"FileChange","Digest":Digest("a"),"FileChange":{"Path":"a.txt","Operation":"write","BeforeVersion":Digest("b"),"BeforeSha256":Digest("b"),"AfterSha256":Digest("c"),"BeforeSize":"0","AfterSize":"1","Diff":"+a"}})
}
fn JobSummary() -> Value {
    json!({"Id":"Job","SessionId":"s","RunId":"r","CallId":"c","Kind":"exec","State":"Running","CreatedAt":"now","UpdatedAt":"now","OutputCursor":"0","OutputTruncated":false,"CancelRequested":false})
}
fn WaitingJob() -> Value {
    json!({"Id":"Job","SessionId":"s","RunId":"r","CallId":"c","Kind":"exec","State":"Queued","CreatedAt":"now","UpdatedAt":"now","OutputCursor":"0","OutputTruncated":false,"CancelRequested":false,"Admission":{"WaitingFor":"Workspace","Since":"2026-12-04T10:05:30.120Z","Holder":"Job","HolderJobId":"earlier"}})
}
fn JobView() -> Value {
    json!({"Summary":JobSummary(),"Preview":{"Kind":"Job","Digest":Digest("a"),"Job":{"Kind":"exec","ExecutorDigest":"e","SideEffect":"None","Input":{},"Prepared":{},"TimeoutSeconds":1,"OutputLimitBytes":1}},"WorkflowSteps":[{"NodeId":"node","Attempt":1,"State":"Completed","Input":{},"StartedAt":"now","UpdatedAt":"now"}],"WorkflowWaits":[{"StepPath":"gate","Kind":"Signal","State":"Waiting","DeadlineUnixMs":1000}],"WorkflowIterations":[{"LoopPath":"Loop","Iteration":0,"State":"Completed","InputDigest":Digest("a"),"UpdatedAt":"now"}]})
}
fn Approval() -> Value {
    json!({"Id":"Approval","SessionId":"s","RunId":"r","Call":{"Id":"Call","Name":"Write","Arguments":{}},"Status":"Pending","Preview":FilePreview(),"Workflow":{"JobId":"Job","StepPath":"batch/0/agent","Attempt":1}})
}
fn ActivityPage() -> Value {
    json!({"Items":[{"Sequence":"1","Id":"Call","StepPath":"batch/0/agent","Attempt":1,"Kind":"Tool","State":"WaitingApproval","Request":{},"StartedAt":"now","UpdatedAt":"now","Preview":FilePreview(),"Approval":Approval()}],"NextCursor":"1","Complete":true})
}
fn Input() -> Value {
    json!({"Id":"Input","SessionId":"s","Request":{"Input":"hello","Priority":"Next"},"State":"Pending","CreatedAt":"now"})
}
fn Cron() -> Value {
    json!({"Id":"Cron","SessionId":"s","Request":{"Cron":"0 9 * * *","Prompt":"report","Timezone":"UTC"},"State":"Scheduled","Recurring":true,"Durable":true,"Fold":"First","ExpiresAtUnixMs":0,"CreatedAtUnixMs":0,"TimezoneDatabaseVersion":"2026a"})
}
fn Agent() -> Value {
    json!({"Identity":{"Id":"Agent","SessionId":"s","Alias":"helper","Definition":{"Id":"helper","Revision":1},"Depth":1,"Context":{},"CreatedAt":"now"},"Execution":{"Id":"Execution","AgentId":"Agent","SessionId":"s","Origin":{"Kind":"User"},"State":"Running","Mode":"Foreground","Budget":{"MaxOutputTokens":100,"MaxTurns":4},"Usage":{"Turns":1,"OwnTokens":1,"DelegatedTokens":2,"ReservedTokens":3},"CreatedAt":"now","DeadlineAt":"Later","UpdatedAt":"now"}})
}
fn Selection() -> Value {
    json!({"Selection":{"Sequence":1,"AttemptId":"attempt","ResultId":"result","ResultDigest":Digest("a"),"Owner":{"Kind":"Run","SessionId":"s","RunId":"r"},"Policy":{"Kind":"Manual"}},"Candidates":[{"Id":"choice","Index":0,"Blocks":[]}],"OutputTokens":1})
}
fn Generation() -> Value {
    json!({"Items":[{"Id":"generation","Space":{"Authority":"local","SpaceId":"notes"},"ConfigurationDigest":Digest("a"),"State":"Ready","Watermark":1,"SourceCount":2,"PreparedSources":2,"ChunkCount":3,"WrittenChunks":3,"Attempt":1,"LeaseEpoch":1}]})
}
fn SourceVersion() -> Value {
    json!({"Source":{"Space":{"Authority":"local","SpaceId":"notes"},"SourceId":"note","Revision":1},"State":"Active","Actor":"User","Provenance":{},"MediaType":"text/plain","Bytes":12})
}
fn SkillSnapshot() -> Value {
    json!({"ConfigSnapshot":{"SkillDefinitions":{"review":{"Id":"Review","Revision":1,"Description":"Review a change","Content":"Review"}}}})
}
fn Capabilities() -> Value {
    json!({"SessionId":"s","Bindings":{"Search":{"Binding":{"Id":"Binding","Revision":1,"Capability":{"Id":"WebSearch","Revision":1},"Instance":{"Id":"Instance","Revision":1},"Parameters":{},"TimeoutSeconds":30,"MaxOutputBytes":1024},"Capability":{"Id":"WebSearch","Version":"1","InputSchema":{},"OutputSchema":{},"ParametersSchema":{},"Streaming":false,"SideEffect":"None","Revision":1},"Instance":{"Id":"Instance","Revision":1,"Driver":"braveWeb","Endpoint":"https://search.invalid","ResourceGroup":"default","MaxConcurrency":1,"Parameters":{}},"DriverDigest":Digest("d")}}})
}
/// Each presentation with a value it accepts and the required fields whose
/// absence it must refuse.
fn Cases() -> Vec<(&'static str, Present, Value, Vec<&'static str>)> {
    vec![
        (
            "Effects::preview",
            |Value, Locale| Effects::Preview(Value, Locale).map(Option::unwrap_or_default),
            FilePreview(),
            vec!["/Digest", "/FileChange/Path", "/FileChange/Diff"],
        ),
        (
            "Effects::receipt",
            |Value, Locale| Effects::Receipt(Value, Locale).map(Option::unwrap_or_default),
            json!({"Kind":"FileChange","FileChange":{"Preview":FilePreview(),"AfterVersion":Digest("c"),"Outcome":"Applied"}}),
            vec!["/FileChange/AfterVersion", "/FileChange/Preview"],
        ),
        (
            "Effects::job",
            Effects::Job,
            JobView(),
            vec![
                "/Summary/Id",
                "/Summary/State",
                "/Summary/OutputCursor",
                "/WorkflowSteps/0/NodeId",
                "/WorkflowSteps/0/State",
                "/WorkflowWaits/0/StepPath",
                "/WorkflowIterations/0/State",
            ],
        ),
        (
            "Effects::jobLine",
            Effects::JobLine,
            JobSummary(),
            vec!["/Id", "/Kind", "/State"],
        ),
        (
            "effects::jobLine admission",
            Effects::JobLine,
            WaitingJob(),
            vec![
                "/Admission/WaitingFor",
                "/Admission/Since",
                "/Admission/HolderJobId",
            ],
        ),
        (
            "Effects::jobOutput",
            Effects::JobOutput,
            json!({"JobId":"Job","NextCursor":"1","Entries":[{"Sequence":"1","Stream":"Stdout","Text":"a"}],"HasMore":false,"Complete":true,"Truncated":false}),
            vec!["/Entries/0/Stream", "/Entries/0/Text", "/Complete"],
        ),
        (
            "Effects::workflowScope",
            Effects::WorkflowScope,
            Approval(),
            vec!["/Workflow/JobId", "/Workflow/StepPath", "/Workflow/Attempt"],
        ),
        (
            "Activity::render",
            Activity::Render,
            ActivityPage(),
            vec![
                "/Items",
                "/NextCursor",
                "/Items/0/Sequence",
                "/Items/0/StepPath",
                "/Items/0/State",
                "/Items/0/Approval/Status",
            ],
        ),
        (
            "Inputs::format",
            Inputs::Format,
            json!({"Pending":[Input()],"Recent":[]}),
            vec![
                "/Pending/0/Id",
                "/Pending/0/State",
                "/Pending/0/Request/Input",
                "/Pending/0/Request/Priority",
            ],
        ),
        (
            "Crons::format",
            Crons::Format,
            json!({"Items":[Cron()],"Recent":[]}),
            vec![
                "/Items/0/Id",
                "/Items/0/State",
                "/Items/0/Request/Cron",
                "/Items/0/Request/Timezone",
                "/Items/0/Request/Prompt",
            ],
        ),
        (
            "crons::format fires",
            Crons::Format,
            json!({"Items":[{"Id":"fire","SessionId":"s","TaskId":"Cron","NominalUnixMs":0,"AcceptedAtUnixMs":0,"InputId":"Input","Cursor":"1"}]}),
            vec!["/Items/0/Id", "/Items/0/InputId"],
        ),
        (
            "Agents::format",
            Agents::Format,
            json!({"Items":[Agent()]}),
            vec![
                "/Items/0/Identity/Alias",
                "/Items/0/Identity/Id",
                "/Items/0/Execution/Id",
                "/Items/0/Execution/State",
                "/Items/0/Execution/DeadlineAt",
                "/Items/0/Execution/Usage/OwnTokens",
            ],
        ),
        (
            "Candidates::terminalFormat",
            Candidates::TerminalFormat,
            Selection(),
            vec![
                "/Selection/AttemptId",
                "/Selection/ResultDigest",
                "/Candidates/0/Id",
            ],
        ),
        (
            "Composition::format",
            Composition::Format,
            Capabilities(),
            vec![
                "/Bindings/Search/Binding/Id",
                "/Bindings/Search/Instance/Driver",
                "/Bindings/Search/Capability",
            ],
        ),
        (
            "Mcp::format",
            Mcp::Format,
            json!({"ServerId":"server","ProtocolVersion":"2025-06-18","Tools":[{"Name":"Tool","Digest":Digest("a"),"Descriptor":{}}]}),
            vec!["/ProtocolVersion", "/Tools/0/Name", "/Tools/0/Digest"],
        ),
        (
            "sourceMemory::format generation",
            SourceMemory::Format,
            Generation(),
            vec!["/Items/0/State"],
        ),
        (
            "sourceMemory::format version",
            SourceMemory::Format,
            SourceVersion(),
            vec!["/Source/SourceId", "/State"],
        ),
        (
            "Skills::format",
            |Value, Locale| Skills::Format(Some(Value), Locale),
            SkillSnapshot(),
            vec![
                "/configSnapshot/skillDefinitions/review/id",
                "/configSnapshot/skillDefinitions/review/description",
            ],
        ),
    ]
}
/// `value` without the member `pointer` names.
fn Without(Value: &Value, Pointer: &str) -> Value {
    let (Parent, Member) = Pointer.rsplit_once('/').unwrap();
    let mut Changed = Value.clone();
    let Removed = match Changed.pointer_mut(Parent).unwrap() {
        Value::Object(Object) => Object.remove(Member).is_some(),
        _ => false,
    };
    assert!(Removed, "{Pointer} is not a member of the fixture");
    Changed
}
#[test]
fn PresentationsRefuseResponsesWithoutTheirRequiredFields() {
    for Language in ["en", "zh-Hans", "la"] {
        let Locale = Locale::New(Language);
        for (Name, Present, Value, Required) in Cases() {
            let Shown = Present(&Value, &Locale);
            assert!(Shown.is_ok(), "{Name}: {:?}", Shown.err());
            for Pointer in Required {
                let Fault = Present(&Without(&Value, Pointer), &Locale)
                    .err()
                    .unwrap_or_else(|| panic!("{Name} accepted a value without {Pointer}"));
                assert_eq!(Fault.Code, "Protocol.Invalid", "{Name} {Pointer}");
            }
        }
    }
}
#[test]
fn OptionalFieldsAreShownAsAbsentRatherThanRefused() {
    let Locale = Locale::New("en");
    for (Present, Value, Optional) in [
        (Effects::Job as Present, JobView(), "/WorkflowWaits"),
        (Effects::WorkflowScope, Approval(), "/Workflow"),
        (Activity::Render, ActivityPage(), "/Items/0/Approval"),
        (Activity::Render, ActivityPage(), "/Items/0/Preview"),
        (
            Agents::Format,
            json!({"Items":[Agent()]}),
            "/Items/0/Execution",
        ),
    ] {
        Present(&Without(&Value, Optional), &Locale).unwrap();
    }
    assert_eq!(Effects::Preview(&Value::Null, &Locale).unwrap(), None);
    assert_eq!(Effects::Receipt(&Value::Null, &Locale).unwrap(), None);
}
#[test]
fn EventPayloadsAndSnapshotMembersOfAnotherShapeAreFaultsAndAbsentOnesAreNothing() {
    let Locale = Locale::New("en");
    let Malformed = json!({"SessionId":"s"});
    for Decode in [
        Context::Format,
        Context::Compaction,
        Context::Automatic,
        Context::Memory,
        SourceMemory::Context,
    ] {
        assert_eq!(Decode(&Value::Null, &Locale).unwrap(), None);
        assert_eq!(
            Decode(&Malformed, &Locale).unwrap_err().Code,
            "Protocol.Invalid"
        );
    }
}
#[test]
fn AQueuedJobShowsWhyItWaitsAndOnlyNamesAJobOfItsOwnSession() {
    for Language in ["en", "zh-Hans", "la"] {
        let Locale = Locale::New(Language);
        let Line = Effects::JobLine(&WaitingJob(), &Locale).unwrap();
        assert!(
            Line.contains("Earlier") && Line.contains("2026-12-04 10:05 UTC"),
            "{Line}"
        );
        let mut Other = WaitingJob();
        Other["Admission"] = json!({"WaitingFor":"Workspace","Since":"2026-12-04T10:05:30Z","Holder":"OtherSession"});
        let Line = Effects::JobLine(&Other, &Locale).unwrap();
        assert!(
            !Line.contains("Earlier") && Line.contains("2026-12-04 10:05 UTC"),
            "{Line}"
        );
        let Detail = Effects::Job(
            &json!({"Summary":WaitingJob(),"Preview":JobView()["Preview"]}),
            &Locale,
        )
        .unwrap();
        assert!(Detail.contains("Earlier"), "{Detail}");
        assert!(
            !Effects::JobLine(&JobSummary(), &Locale)
                .unwrap()
                .contains("UTC")
        );
        let mut Malformed = WaitingJob();
        Malformed["Admission"]["Since"] = json!("yesterday");
        assert_eq!(
            Effects::JobLine(&Malformed, &Locale).unwrap_err().Code,
            "Protocol.Invalid"
        );
    }
}

#[test]
fn AWorktreeLineShowsItsBranchHolderAndWhatRemovalWouldDiscard() {
    use ArmillaryProtocol::{WorktreeChanges, WorktreeState, WorktreeView};
    let View = WorktreeView {
        Id: "W1".into(),
        WorkspaceId: "Work".into(),
        Name: "Feature".into(),
        Branch: "armillary/feature".into(),
        BaseCommit: "A".repeat(40),
        Path: "/data/worktrees/work/feature".into(),
        State: WorktreeState::Ready,
        CreatedAt: "2026-12-05T10:00:00Z".into(),
        UpdatedAt: "2026-12-05T10:00:00Z".into(),
        SessionId: Some("S1".into()),
        Changes: Some(WorktreeChanges {
            Files: 3,
            Commits: 2,
        }),
        Error: None,
    };
    for Language in ["en", "zh-Hans", "la"] {
        let Locale = Locale::New(Language);
        let Line = ArmillaryCli::Worktrees::Line(&Locale, &View);
        for Part in ["W1", "Feature", "armillary/feature", "S1", "3", "2"] {
            assert!(Line.contains(Part), "{Line}");
        }
        let Unknown = WorktreeView {
            SessionId: None,
            Changes: None,
            ..View.clone()
        };
        assert_ne!(ArmillaryCli::Worktrees::Line(&Locale, &Unknown), Line);
        // A removed worktree shows no holder or changes.
        let Removed = WorktreeView {
            State: WorktreeState::Removed,
            ..View.clone()
        };
        assert!(!ArmillaryCli::Worktrees::Line(&Locale, &Removed).contains("S1"));
    }
}

#[test]
fn SharedResourceListsStayAlignedAndKeepEvidenceAndDraftDocuments() {
    use ArmillaryCli::{Present, Views::Resources};
    for Language in ["en", "zh-Hans", "la"] {
        let Locale = Locale::New(Language);
        let Research = ArmillaryCli::Research::View {
            Kind: ArmillaryCli::Research::ViewKind::Providers,
            Value: json!({"Providers":[{"Id":"searxng","ParametersSchema":{"type":"object"}}],"EgressRefs":["Fixture"],"SessionToolsAvailable":true}),
        };
        let Fixture = SkillSnapshot();
        let Tables = [
            Resources::Agents(&json!({"Items":[Agent()]}), &Locale, Some(56)),
            Resources::Crons(&json!({"Items":[Cron()]}), &Locale, Some(56)),
            Resources::Candidates(&Selection(), &Locale, Some(56)),
            Resources::Composition(&Capabilities(), &Locale, Some(56)),
            Resources::Research(&Research, &Locale, Some(56)),
            Resources::Mcp(
                &json!({"ServerId":"server","ProtocolVersion":"2025-06-18","Tools":[{"Name":"Tool","Digest":Digest("a"),"Descriptor":{"Description":"read-only tool"}}]}),
                &Locale,
                Some(56),
            ),
            Resources::Skills(Some(&Fixture), &Locale, Some(56)),
            Resources::SourceMemory(&json!({"Items":[SourceVersion()]}), &Locale, Some(56)),
            ArmillaryCli::Gateway::Document(
                &json!({"Items":[{"Call":{"CallId":"call-1"},"Attempt":{"AttemptId":"attempt-1","State":"Settled","Decision":{"Target":{"Model":"gateway-model"}}}}]}),
                &Locale,
                Some(56),
            ),
        ];
        for Table in Tables {
            let Table = Table.unwrap();
            assert!(
                (1..=56).contains(&Table.TableWidth()),
                "{}",
                Table.Unstyled()
            );
            assert!(Table.Reflow(56).iter().all(|Row| Present::Width(Row) <= 56));
        }
        let Configuration = json!({"Kind":"Bindings","Configuration":{"Id":"example","nativeFields":{"off":false,"unicode":"星"}}});
        let Shown = Resources::Draft(&Configuration, &Locale, Some(20))
            .unwrap()
            .Unstyled();
        assert!(Shown.contains(r#""off": false"#) && Shown.contains(r#""unicode": "星""#));
    }
}
