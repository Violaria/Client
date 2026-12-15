//! Resource views shared by command output and the terminal workbench.
use super::{Cell, Header, Reference};
use crate::{
    Locale,
    Messages::Message as M,
    Present::{Detail, Dim, Plain, Record, Role, Row, Span, State, Table, Text},
    Research::{View, ViewKind},
    Transport::Result,
    Wire::{Items, Number, OptionalText, Pretty, Text},
};
use serde_json::Value;

fn AppendTable(
    Output: &mut Text,
    Table: &Table,
    Empty: M<'_>,
    Locale: &Locale,
    Limit: Option<usize>,
) {
    if Table.Len() == 0 {
        Output.Row(vec![Dim(Locale.T(Empty))]);
    } else {
        Output.Table(Table, Limit).Summary(Locale.T(M::ListTotal {
            Total: &Table.Len().to_string(),
        }));
    }
}

fn Cursor(Output: &mut Text, Label: M<'_>, Value: Option<&Value>, Locale: &Locale) {
    if let Some(Value) = Value.filter(|Value| !Value.is_null()) {
        Output.Row(vec![
            Dim(Locale.T(Label)),
            Plain("  "),
            Plain(Display(Value)),
        ]);
    }
}

fn Display(Value: &Value) -> String {
    match Value {
        Value::String(Text) => Text.clone(),
        Value::Null => "—".into(),
        Other => Other.to_string(),
    }
}

fn StateCell(Value: &Value, Locale: &Locale) -> Row {
    if let Some(Name) = Value.as_str() {
        State(Locale, Name)
    } else {
        vec![Dim(Locale.T(M::ValueNone))]
    }
}

pub fn Agents(Value: &Value, Locale: &Locale, Limit: Option<usize>) -> Result<Text> {
    let Some(Entries) = Value["Items"].as_array() else {
        return AgentDetail(Value, Locale);
    };
    let mut Output = Text::Lines(&Locale.T(M::AgentHelp));
    let mut Table = Header(
        Locale,
        [
            M::ColumnItem,
            M::ColumnName,
            M::AgentExecution,
            M::ColumnState,
        ],
    );
    for Item in Entries {
        let Identity = &Item["Identity"];
        let (Id, Name) = if Identity.is_object() {
            let Name = match Identity["Name"].as_str() {
                Some(Name) => Name,
                None => Text(Identity, "Alias")?,
            };
            (Text(Identity, "Id")?, Name)
        } else {
            (Text(Item, "Id")?, OptionalText(Item, "Kind"))
        };
        let Execution = &Item["Execution"];
        let Condition = if Execution.is_object() {
            &Execution["State"]
        } else {
            &Item["State"]
        };
        Table.Push(vec![
            Cell(Id),
            Cell(Name),
            Cell(Display(match Item.get("Execution") {
                Some(Execution) => &Execution["Id"],
                None => &Item["Id"],
            })),
            StateCell(Condition, Locale),
        ]);
    }
    AppendTable(&mut Output, &Table, M::AgentEmptyList, Locale, Limit);
    Cursor(&mut Output, M::After, Value.get("NextCursor"), Locale);
    for Item in Entries {
        if Item.get("Identity").is_some()
            || Item.get("Budget").is_some()
            || Item.get("Preview").is_some()
        {
            Output.Blank().Append(AgentDetail(Item, Locale)?);
        }
    }
    Output.Blank().Line(Locale.T(M::AgentCommands));
    Ok(Output)
}

fn AgentDetail(Value: &Value, Locale: &Locale) -> Result<Text> {
    let mut Output = Text::default();
    let mut Fields = Detail::default();
    if let Some(Identity) = Value.get("Identity") {
        Fields
            .Text(Locale.T(M::ColumnItem), Text(Identity, "Id")?)
            .Text(
                Locale.T(M::ColumnName),
                match Identity["Name"].as_str() {
                    Some(Name) => Name,
                    None => Text(Identity, "Alias")?,
                },
            )
            .Text(
                Locale.T(M::AgentParent),
                Display(&Identity["ParentAgentId"]),
            )
            .Text(
                Locale.T(M::AgentDefinition),
                Reference(&Identity["Definition"])?,
            );
    }
    let Execution = match Value.get("Execution") {
        Some(Execution) => Execution,
        None => Value,
    };
    if Execution.get("Budget").is_some() {
        let Usage = &Execution["Usage"];
        let Allocated = ["OwnTokens", "ReservedTokens", "DelegatedTokens"]
            .into_iter()
            .try_fold(0u128, |Total, Key| {
                Number(Usage, Key).map(|Count| Total + u128::from(Count))
            })?;
        Fields
            .Text(Locale.T(M::AgentExecution), Text(Execution, "Id")?)
            .Push(
                Locale.T(M::ColumnState),
                State(Locale, Text(Execution, "State")?),
            )
            .Text(Locale.T(M::AgentParent), Display(&Execution["Origin"]))
            .Text(
                Locale.T(M::AgentMode),
                Locale.T(if Execution["Mode"] == "Foreground" {
                    M::AgentForeground
                } else {
                    M::AgentBackground
                }),
            )
            .Text(Locale.T(M::AgentDeadline), Text(Execution, "DeadlineAt")?)
            .Text(
                Locale.T(M::AgentBudget),
                format!("{Allocated} / {}", Execution["Budget"]["MaxOutputTokens"]),
            )
            .Text(
                Locale.T(M::AgentTurns),
                format!("{} / {}", Usage["Turns"], Execution["Budget"]["MaxTurns"]),
            );
        if let Some(Checkpoint) = Execution.get("Compaction") {
            Fields.Text(
                Locale.T(M::AgentCompaction),
                crate::Context::CompactionDetail(Checkpoint, Locale)?,
            );
        }
        if let Some(Error) = Execution.get("Error") {
            Fields.Text(Locale.T(M::ColumnReason), Display(&Error["Code"]));
        }
        Output.Rows(Fields.Rows());
        if let Some(Text) = Execution["ResultText"].as_str() {
            Output.Append(Text::Lines(Text));
        }
    } else if let Some(Kind) = Value["Kind"].as_str() {
        Fields
            .Text(
                Locale.T(M::ColumnKind),
                Locale.T(if Kind == "Model" {
                    M::ActivityModel
                } else {
                    M::ActivityTool
                }),
            )
            .Text(Locale.T(M::ColumnItem), Text(Value, "Id")?)
            .Push(
                Locale.T(M::ColumnState),
                State(Locale, Text(Value, "State")?),
            );
        Output.Rows(Fields.Rows()).Append(Record(Value));
        if let Some(Preview) = crate::Effects::Preview(&Value["Preview"], Locale)? {
            Output.Append(Text::Lines(&Preview));
        }
    } else if Value.get("Identity").is_some() {
        Output.Rows(Fields.Rows());
    } else {
        if Value.get("Pending").is_some() {
            Output.Line(Locale.T(M::AgentPending));
        }
        Output.Append(Record(Value));
    }
    Ok(Output)
}

pub fn Crons(Value: &Value, Locale: &Locale, Limit: Option<usize>) -> Result<Text> {
    let mut Output = Text::Lines(&Locale.T(M::CronHelp));
    let mut Details = Text::default();
    if let Some(Pending) = Value.get("Pending") {
        Output
            .Heading(Locale.T(M::CronPending))
            .Append(Record(Pending));
    }
    let mut Schedules = Header(
        Locale,
        [M::ColumnItem, M::ColumnState, M::ColumnKind, M::CronNext],
    );
    let mut Fires = Header(Locale, [M::ColumnItem, M::InputId, M::CronNominal]);
    let Entries = ["Items", "Recent"]
        .into_iter()
        .flat_map(|Key| Value[Key].as_array().into_iter().flatten());
    let Entries = Entries.chain(Value.get("Id").map(|_| Value));
    for Entry in Entries {
        let Id = Text(Entry, "Id")?;
        if let Some(Request) = Entry.get("Request") {
            let When = format!(
                "{} · {}",
                Text(Request, "Cron")?,
                Text(Request, "Timezone")?
            );
            Schedules.Push(vec![
                Cell(Id),
                State(Locale, Text(Entry, "State")?),
                Cell(When),
                Cell(Display(&Entry["NextDueUnixMs"])),
            ]);
            let mut Detail = Detail::default();
            Detail.Text(Locale.T(M::ColumnItem), Id).Text(
                Locale.T(M::ColumnKind),
                Locale.T(if Entry["Durable"] == true {
                    M::CronDurable
                } else {
                    M::CronHostLifetime
                }),
            );
            Details
                .Blank()
                .Rows(Detail.Rows())
                .Append(Text::Lines(Text(Request, "Prompt")?));
        } else {
            Fires.Push(vec![
                Cell(Id),
                Cell(Text(Entry, "InputId")?),
                Cell(Display(&Entry["NominalUnixMs"])),
            ]);
        }
        if let Some(Error) = Entry.get("Error") {
            Details.Row(vec![Span(Text(Error, "Code")?, Role::Bad)]);
        }
    }
    if Schedules.Len() > 0 {
        Output.Heading(Locale.T(M::Crons)).Table(&Schedules, Limit);
    }
    if Fires.Len() > 0 {
        Output.Heading(Locale.T(M::CronFires)).Table(&Fires, Limit);
    }
    if Schedules.Len() + Fires.Len() == 0 && Value.get("Pending").is_none() {
        Output.Line(Locale.T(M::CronEmpty));
    }
    Output.Append(Details);
    Cursor(&mut Output, M::Before, Value.get("Before"), Locale);
    Output.Blank().Line(Locale.T(M::CronCommands));
    Ok(Output)
}

pub fn Hooks(Value: &Value, Locale: &Locale, Limit: Option<usize>) -> Result<Text> {
    use ArmillaryProtocol::HookEvent;
    let Hooks: ArmillaryProtocol::HookList = crate::Wire::Decode(Value)?;
    let mut Output = Text::default();
    let mut Table = Header(
        Locale,
        [
            M::ColumnItem,
            M::ColumnVersion,
            M::HookEvent,
            M::HookTools,
            M::Workspace,
            M::CommandTimeout,
        ],
    );
    for Item in Hooks.Items {
        Table.Push(vec![
            Cell(Item.Hook),
            Cell(Item.Version),
            Cell(Locale.T(crate::Hooks::EventLabel(&Item.Event))),
            Cell(match (Item.Event, Item.Tools) {
                (_, Some(Tools)) => Tools.join(", "),
                (HookEvent::PreToolUse | HookEvent::PostToolUse, None) => Locale.T(M::HookAllTools),
                _ => "—".into(),
            }),
            Cell(match Item.Workspaces {
                Some(Workspaces) => Workspaces.join(", "),
                None => Locale.T(M::HookAllWorkspaces),
            }),
            Cell(Item.TimeoutSeconds.to_string()),
        ]);
    }
    AppendTable(&mut Output, &Table, M::HookEmpty, Locale, Limit);
    Ok(Output)
}

pub fn PermissionRules(Value: &Value, Locale: &Locale, Limit: Option<usize>) -> Result<Text> {
    let mut Output = Text::default();
    let mut Table = Header(
        Locale,
        [
            M::PermissionRuleCovers,
            M::PermissionRuleScope,
            M::ColumnItem,
        ],
    );
    for Item in crate::PermissionRules::List(Value)?.Items {
        Table.Push(vec![
            Cell(crate::PermissionRules::Label(&Item.Rule, Locale)),
            Cell(match &Item.SessionId {
                Some(Session) => format!("{} · {Session}", Item.WorkspaceId),
                None => Item.WorkspaceId,
            }),
            Cell(Item.Id),
        ]);
    }
    AppendTable(&mut Output, &Table, M::PermissionRuleEmpty, Locale, Limit);
    Ok(Output)
}

pub fn Mcp(Value: &Value, Locale: &Locale, Limit: Option<usize>) -> Result<Text> {
    let mut Output = Text::Lines(&Locale.T(M::McpProbeNote));
    if Value.get("ServerId").is_some() {
        let Discovery: ArmillaryProtocol::McpDiscovery = crate::Wire::Decode(Value)?;
        let mut Detail = Detail::default();
        Detail
            .Text(Locale.T(M::ColumnItem), &Discovery.ServerId)
            .Text(Locale.T(M::ColumnProtocol), &Discovery.ProtocolVersion);
        if let Some(Info) = Discovery.ServerInfo {
            Detail
                .Text(Locale.T(M::ColumnName), Info.Name)
                .Text(Locale.T(M::ColumnVersion), Info.Version);
        }
        Output.Rows(Detail.Rows());
        let mut Table = Header(Locale, [M::ColumnTool, M::CandidateDigest]);
        for Item in &Discovery.Tools {
            Table.Push(vec![Cell(&Item.Name), Cell(&Item.Digest)]);
        }
        AppendTable(&mut Output, &Table, M::McpEmpty, Locale, Limit);
        for Item in Discovery.Tools {
            Output.Heading(Item.Name).Append(Record(&Item.Descriptor));
        }
    } else {
        let Connections: ArmillaryProtocol::McpConnectionList = crate::Wire::Decode(Value)?;
        let mut Table = Header(
            Locale,
            [
                M::ColumnItem,
                M::ColumnProtocol,
                M::McpTransport,
                M::ColumnState,
                M::McpCapacity,
                M::CommandTimeout,
                M::Workspace,
                M::McpTools,
            ],
        );
        for Item in Connections.Items {
            let Condition = match Item.State {
                ArmillaryProtocol::McpConnectionState::Idle => M::McpIdle,
                ArmillaryProtocol::McpConnectionState::Connected => M::McpConnected,
                ArmillaryProtocol::McpConnectionState::Unavailable => M::McpUnavailable,
            };
            Table.Push(vec![
                Cell(Item.Id),
                Cell(Item.ProtocolVersion),
                Cell(crate::Wire::Name(&Item.Transport)?),
                Cell(Locale.T(Condition)),
                Cell(format!(
                    "{}/{}",
                    Item.ActiveConnections, Item.MaxConnections
                )),
                Cell(Item.TimeoutSeconds.to_string()),
                Cell(Item.Workspaces.join(", ")),
                Cell(Item.Tools.join(", ")),
            ]);
        }
        AppendTable(&mut Output, &Table, M::McpEmpty, Locale, Limit);
    }
    Ok(Output)
}

pub fn Composition(Value: &Value, Locale: &Locale, Limit: Option<usize>) -> Result<Text> {
    let Capabilities: ArmillaryProtocol::SessionCapabilities = crate::Wire::Decode(Value)?;
    let mut Output = Text::default();
    let mut Table = Header(
        Locale,
        [
            M::CapabilityAlias,
            M::CapabilityBinding,
            M::Composition,
            M::CapabilityModel,
            M::CapabilityDriver,
        ],
    );
    for (Alias, Resolved) in &Capabilities.Bindings {
        let Binding = &Resolved.Binding;
        let Instance = &Resolved.Instance;
        Table.Push(vec![
            Cell(Alias),
            Cell(format!("{}@{}", Binding.Id, Binding.Revision)),
            Cell(format!(
                "{}@{}",
                Resolved.Capability.Id, Resolved.Capability.Revision
            )),
            Cell(match &Binding.Model {
                Some(Model) => Model.as_str(),
                None => "—",
            }),
            Cell(format!(
                "{} · {}@{}",
                crate::App::Configuration::DriverName(&Instance.Driver),
                Instance.Id,
                Instance.Revision
            )),
        ]);
    }
    AppendTable(&mut Output, &Table, M::CompositionEmpty, Locale, Limit);
    for (Alias, Resolved) in Capabilities.Bindings {
        if Resolved
            .Binding
            .Parameters
            .as_object()
            .is_some_and(|Parameters| !Parameters.is_empty())
        {
            Output
                .Heading(format!("{} · {Alias}", Locale.T(M::CapabilityParameters)))
                .Append(Record(&Resolved.Binding.Parameters));
        }
    }
    Ok(Output)
}

pub fn Skills(Snapshot: Option<&Value>, Locale: &Locale, Limit: Option<usize>) -> Result<Text> {
    let mut Output = Text::Lines(&Locale.T(M::SkillCommandsHelp));
    Output.Line(Locale.T(M::CompactHelp));
    Output.Line(Locale.T(M::AutocompactHelp));
    Output.Line(Locale.T(M::SettingsHelp));
    let mut Table = Header(
        Locale,
        [
            M::SkillCommands,
            M::ColumnVersion,
            M::LayerSource,
            M::ColumnDescription,
        ],
    );
    if let Some(Definitions) =
        Snapshot.and_then(|Snapshot| Snapshot["ConfigSnapshot"]["SkillDefinitions"].as_object())
    {
        for (Alias, Skill) in Definitions
            .iter()
            .filter(|(_, Skill)| Skill["UserInvocable"] != false)
        {
            Table.Push(vec![
                Cell(format!("/{Alias}")),
                Cell(Reference(Skill)?),
                Cell(crate::Context::Level(
                    Snapshot
                        .and_then(|Data| {
                            Data["ConfigSnapshot"]["Settings"]["Skills"][Alias].as_str()
                        })
                        .unwrap_or("Recipe"),
                    Locale,
                )),
                Cell(Text(Skill, "Description")?),
            ]);
        }
    }
    AppendTable(&mut Output, &Table, M::SkillCommandsEmpty, Locale, Limit);
    Ok(Output)
}

pub fn Candidates(Value: &Value, Locale: &Locale, Limit: Option<usize>) -> Result<Text> {
    let mut Output = Text::Lines(&Locale.T(M::CandidateTerminalHelp));
    Output.Line(Locale.T(M::CandidatePreviewHelp));
    if Value.get("Mutation").is_some() {
        Output
            .Heading(Locale.T(M::CandidatePending))
            .Append(Record(Value));
        return Ok(Output);
    }
    if let Some(Entries) = Value["Items"].as_array() {
        let mut Table = Header(
            Locale,
            [
                M::CandidateAttempt,
                M::CandidateDigest,
                M::CandidateId,
                M::CandidateOwner,
                M::ColumnKind,
            ],
        );
        for Selection in Entries {
            Table.Push(vec![
                Cell(Text(Selection, "AttemptId")?),
                Cell(Text(Selection, "ResultDigest")?),
                Cell(Display(&Selection["CandidateId"])),
                Cell(Display(&Selection["Owner"])),
                Cell(Locale.T(CandidatePolicy(Selection))),
            ]);
        }
        AppendTable(&mut Output, &Table, M::CandidateEmpty, Locale, Limit);
        if Limit.is_some_and(|Limit| {
            Table
                .Rows(None)
                .iter()
                .any(|Row| crate::Present::Width(Row) > Limit)
        }) {
            let mut Attempts = Detail::default();
            for Selection in Entries {
                Attempts.Text(Locale.T(M::CandidateAttempt), Text(Selection, "AttemptId")?);
            }
            Output.Blank().Rows(Attempts.Rows());
        }
    } else {
        let Selected = Value
            .get("Selection")
            .or_else(|| Value.get("AttemptId").map(|_| Value));
        if let Some(Selection) = Selected {
            let mut Detail = Detail::default();
            Detail
                .Text(Locale.T(M::CandidateAttempt), Text(Selection, "AttemptId")?)
                .Text(
                    Locale.T(M::CandidateDigest),
                    Text(Selection, "ResultDigest")?,
                )
                .Text(Locale.T(M::CandidateOwner), Display(&Selection["Owner"]));
            Output.Blank().Rows(Detail.Rows());
            Output.Line(Locale.T(CandidatePolicy(Selection)));
            Output.Line(match Selection["CandidateId"].as_str() {
                Some(Id) => Locale.T(M::CandidateSelected { Id }),
                None => Locale.T(M::CandidateUnselected),
            });
        }
        if let Some(Entries) = Value["Candidates"].as_array() {
            let mut Table = Header(Locale, [M::CandidateId, M::ColumnItem]);
            for Candidate in Entries {
                let Id = Text(Candidate, "Id")?;
                Table.Push(vec![Cell(Id), Cell(Display(&Candidate["Index"]))]);
            }
            AppendTable(&mut Output, &Table, M::CandidateEmpty, Locale, Limit);
            for Candidate in Entries {
                Output.Heading(Text(Candidate, "Id")?);
                // JSON preserves the exact inert preview, including escaped control characters.
                Output.Append(Text::Lines(&Pretty(&Candidate["Blocks"])));
            }
        }
    }
    if Value.get("Items").is_none()
        && Value.get("Selection").is_none()
        && Value.get("AttemptId").is_none()
        && Value.get("Candidates").is_none()
    {
        if Value.is_null() {
            Output.Line(Locale.T(M::CandidateEmpty));
        } else {
            Output.Append(Record(Value));
        }
    }
    if let Some(Next) = Value["NextSequence"].as_u64() {
        Output.Row(vec![Dim(format!("/candidate list {Next}"))]);
    }
    Ok(Output)
}

fn CandidatePolicy(Selection: &Value) -> M<'static> {
    match Selection["Policy"]["Kind"].as_str() {
        Some("Manual") => M::CandidatePolicyManual,
        Some("Index") => M::CandidatePolicyIndex,
        _ => M::CandidatePolicyModel,
    }
}

pub fn Draft(Value: &Value, Locale: &Locale, _Limit: Option<usize>) -> Result<Text> {
    let mut Output = Text::Lines(&Locale.T(M::RecipeEditorHint));
    if let Some(Configuration) = Value.get("Configuration") {
        let mut Metadata = Value.clone();
        Metadata
            .as_object_mut()
            .expect("Draft response is an object")
            .remove("Configuration");
        Output
            .Blank()
            .Append(Record(&Metadata))
            .Blank()
            .Append(Text::Lines(&Pretty(Configuration)));
    } else {
        Output.Blank().Append(Record(Value));
    }
    Ok(Output)
}

pub fn Research(View: &View, Locale: &Locale, Limit: Option<usize>) -> Result<Text> {
    let Value = &View.Value;
    let mut Output = Text::default();
    match View.Kind {
        ViewKind::Providers => {
            Output.Line(Locale.T(if Value["SessionToolsAvailable"] == true {
                M::ResearchToolsAvailable
            } else {
                M::ResearchToolsUnavailable
            }));
            let mut Detail = Detail::default();
            Detail.Text(Locale.T(M::ResearchEgress), Display(&Value["EgressRefs"]));
            Output.Rows(Detail.Rows());
            let mut Table = Header(Locale, [M::ColumnItem, M::ColumnDescription]);
            for Provider in Items(Value, "Providers")? {
                Table.Push(vec![
                    Cell(Text(Provider, "Id")?),
                    Cell(OptionalText(Provider, "Description")),
                ]);
            }
            AppendTable(&mut Output, &Table, M::ListEmpty, Locale, Limit);
            for Provider in Items(Value, "Providers")? {
                Output
                    .Heading(format!(
                        "{} · {}",
                        Text(Provider, "Id")?,
                        Locale.T(M::ResearchParameters)
                    ))
                    .Append(Record(&Provider["ParametersSchema"]));
            }
        }
        ViewKind::Evidence if Value.get("OriginalUrl").is_none() => {
            let mut Detail = Detail::default();
            Detail
                .Text(Locale.T(M::SessionId), Text(Value, "SessionId")?)
                .Text(
                    Locale.T(M::ResearchRetrievedAt),
                    Display(&Value["RetrievedAt"]),
                )
                .Text(Locale.T(M::Instance), Reference(&Value["Instance"])?);
            Output
                .Line(Locale.T(M::ResearchStoredNote))
                .Rows(Detail.Rows());
            if Value["Truncated"] == true {
                Output.Line(Locale.T(M::ResearchTruncated));
            }
            Output.Append(Text::Lines(Text(Value, "Query")?));
            let mut Table = Header(Locale, [M::ColumnItem, M::ColumnName, M::ResearchFinalUrl]);
            for Item in Items(Value, "Results")? {
                Table.Push(vec![
                    Cell(Number(Item, "Rank")?.to_string()),
                    Cell(Text(Item, "Title")?),
                    Cell(Text(Item, "Url")?),
                ]);
            }
            AppendTable(&mut Output, &Table, M::ListEmpty, Locale, Limit);
            for Item in Items(Value, "Results")? {
                Output
                    .Heading(Text(Item, "Title")?)
                    .Line(Text(Item, "Url")?)
                    .Append(Text::Lines(Text(Item, "Snippet")?));
            }
            if Value["PartialErrors"]
                .as_array()
                .is_some_and(|Entries| !Entries.is_empty())
            {
                Output
                    .Heading(Locale.T(M::ResearchPartialErrors))
                    .Append(Record(&Value["PartialErrors"]));
            }
        }
        ViewKind::Evidence => return ResearchPage(Value, Locale),
        ViewKind::Configuration => {
            Output
                .Line(Locale.T(M::ConfigEffect))
                .Append(Text::Lines(&Pretty(Value)));
        }
        ViewKind::Session => {
            Output
                .Line(Locale.T(M::ResearchSession))
                .Line(Locale.T(M::ConfigEffect));
            if Value["Resolved"].is_null() {
                Output.Line(Locale.T(M::ResearchNoBinding));
            }
            Output.Append(Record(Value));
        }
        ViewKind::Pending | ViewKind::Collection => {
            Output
                .Line(Locale.T(if matches!(View.Kind, ViewKind::Pending) {
                    M::ResearchPendingHelp
                } else {
                    M::ResearchCollected
                }))
                .Append(Record(Value));
        }
    }
    Ok(Output)
}

fn ResearchPage(Value: &Value, Locale: &Locale) -> Result<Text> {
    let mut Output = Text::Lines(&Locale.T(M::ResearchStoredNote));
    let mut Detail = Detail::default();
    Detail
        .Text(Locale.T(M::SessionId), Text(Value, "SessionId")?)
        .Text(
            Locale.T(M::ResearchRetrievedAt),
            Display(&Value["RetrievedAt"]),
        )
        .Text(
            Locale.T(M::ResearchOriginalUrl),
            Text(Value, "OriginalUrl")?,
        )
        .Text(Locale.T(M::ResearchFinalUrl), Text(Value, "FinalUrl")?)
        .Text(
            Locale.T(M::ColumnKind),
            format!(
                "HTTP {} · {} · {}",
                Value["Status"],
                Text(Value, "MediaType")?,
                Text(Value, "Parser")?
            ),
        )
        .Text(
            Locale.T(M::ResearchTextRange),
            format!("{}–{}", Value["Text"]["Start"], Value["Text"]["End"]),
        )
        .Text("SHA-256", Text(&Value["Raw"], "Sha256")?);
    Output.Rows(Detail.Rows());
    if Value["Truncated"] == true {
        Output.Line(Locale.T(M::ResearchTruncated));
    }
    if let Some(Reason) = Value.get("UnsupportedReason") {
        Output.Append(Record(Reason));
    }
    Output
        .Blank()
        .Append(Text::Lines(Text(&Value["Text"], "Text")?));
    Ok(Output)
}

pub fn SourceMemory(Value: &Value, Locale: &Locale, Limit: Option<usize>) -> Result<Text> {
    let mut Output = Text::Lines(&Locale.T(M::SourceMemoryTitle));
    let Entries = Value.as_array().or_else(|| Value["Items"].as_array());
    if let Some(Entries) = Entries {
        let mut Table = Header(
            Locale,
            [M::SourceMemorySourceId, M::ColumnRevision, M::ColumnState],
        );
        for Entry in Entries {
            let Source = match Entry.get("Source") {
                Some(Explicit) => Explicit,
                // Citations can contain their own source.
                None => &Entry["Citation"]["Source"],
            };
            Table.Push(vec![
                Cell(Display(match Source.get("SourceId") {
                    Some(Id) => Id,
                    None => &Entry["Id"],
                })),
                Cell(Display(&Source["Revision"])),
                StateCell(&Entry["State"], Locale),
            ]);
        }
        AppendTable(&mut Output, &Table, M::SourceMemoryEmpty, Locale, Limit);
        for Entry in Entries {
            SourceMemoryDetail(Entry, Locale, &mut Output)?;
        }
    } else {
        SourceMemoryDetail(Value, Locale, &mut Output)?;
        if Output.Rows.len() == 1 {
            Output.Line(Locale.T(M::SourceMemoryEmpty));
        }
    }
    for Key in ["NextOffset", "NextAfterId"] {
        Cursor(&mut Output, M::After, Value.get(Key), Locale);
    }
    Ok(Output)
}

fn SourceMemoryDetail(Value: &Value, Locale: &Locale, Output: &mut Text) -> Result<()> {
    if let Some(Entries) = Value.as_array() {
        for Entry in Entries {
            SourceMemoryDetail(Entry, Locale, Output)?;
        }
        return Ok(());
    }
    let mut Detail = Detail::default();
    if let Some(Source) = Value.get("Source").filter(|_| Value.get("Bytes").is_some()) {
        Detail
            .Text(Locale.T(M::SourceMemorySourceId), Text(Source, "SourceId")?)
            .Text(Locale.T(M::ColumnRevision), Display(&Source["Revision"]))
            .Push(
                Locale.T(M::ColumnState),
                State(Locale, Text(Value, "State")?),
            )
            .Text(Locale.T(M::FieldOutputBytes), Display(&Value["Bytes"]));
    } else if let Some(Id) = Value["Id"].as_str() {
        Detail.Text(Locale.T(M::ColumnItem), Id);
        if Value.get("State").is_some() {
            Detail.Push(Locale.T(M::ColumnState), StateCell(&Value["State"], Locale));
        }
    }
    let Source = &Value["Citation"]["Source"];
    if Source.is_object() {
        let Space = &Source["Space"];
        Detail
            .Text(
                Locale.T(M::SourceMemoryScope),
                format!(
                    "{} / {}",
                    Display(&Space["Authority"]),
                    Display(&Space["SpaceId"])
                ),
            )
            .Text(
                Locale.T(M::SourceMemorySourceId),
                Display(&Source["SourceId"]),
            )
            .Text(Locale.T(M::ColumnRevision), Display(&Source["Revision"]));
    }
    for (Key, Label) in [
        ("Identity", M::SourceMemoryScope),
        ("GrantId", M::SourceMemoryGrant),
        ("ErrorCode", M::ColumnReason),
    ] {
        if let Some(Field) = Value.get(Key) {
            Detail.Text(Locale.T(Label), Display(Field));
        }
    }
    Output.Rows(Detail.Rows());
    if let Some(Content) = Value["Content"].as_str() {
        Output.Blank().Append(Text::Lines(Content));
    }
    if Value.get("PublicKey").is_some() {
        Output.Heading(Locale.T(M::SourceMemoryIdentity));
    }
    if Value.get("PublicKey").is_some() || Value.get("Payload").is_some() {
        Output.Append(Text::Lines(&Pretty(Value)));
    }
    if Value.get("PreparedSources").is_some() {
        for (Done, Total) in [
            ("PreparedSources", "SourceCount"),
            ("WrittenChunks", "ChunkCount"),
        ] {
            Output.Line(Locale.T(M::SourceMemoryProgress {
                Id: Text(Value, "Id")?,
                State: &Locale.State(Text(Value, "State")?),
                Done: &Display(&Value[Done]),
                Total: &Display(&Value[Total]),
            }));
        }
    }
    if let Some(Stages) = Value["Stages"].as_array() {
        for Stage in Stages {
            Output.Line(Locale.T(M::SourceMemoryStage {
                Stage: Text(Stage, "Name")?,
                State: &Locale.State(Text(Stage, "State")?),
                Reason: OptionalText(Stage, "Reason"),
            }));
        }
    }
    if Value.get("SourceWatermark").is_some() {
        Output.Line(Locale.T(M::SourceMemoryWatermarks {
            Source: &Display(&Value["SourceWatermark"]),
            Index: &Display(&Value["IndexWatermark"]),
        }));
    }
    if Value.get("Withheld").is_some() {
        Output.Line(Locale.T(M::SourceMemoryWithheld {
            Withheld: &Display(&Value["Withheld"]),
            Truncated: &Display(&Value["Truncated"]),
        }));
    }
    for Key in [
        "Document", "Version", "Receipt", "Captures", "Indexes", "Grants",
    ] {
        if let Some(Nested) = Value.get(Key) {
            SourceMemoryDetail(Nested, Locale, Output)?;
        }
    }
    Ok(())
}

pub fn Gateway(
    Value: &Value,
    Locale: &Locale,
    Limit: Option<usize>,
    Detail: Option<Text>,
) -> Result<Text> {
    let mut Output = Text::default();
    if let Some(Entries) = Value["Items"].as_array() {
        let Usage = Entries
            .first()
            .is_some_and(|Item| Item.get("Attempt").is_some());
        let mut Table = Header(
            Locale,
            [
                if Usage {
                    M::GatewayUsageAttempt
                } else {
                    M::ColumnItem
                },
                M::ColumnModel,
                M::ColumnState,
            ],
        );
        for Item in Entries {
            if let Some(Attempt) = Item.get("Attempt") {
                Table.Push(vec![
                    Cell(Text(Attempt, "AttemptId")?),
                    Cell(Display(&Attempt["Decision"]["Target"]["Model"])),
                    StateCell(&Attempt["State"], Locale),
                ]);
            } else {
                let Id = Item["Id"]
                    .as_str()
                    .or_else(|| Item["Name"].as_str())
                    .or_else(|| Item["Model"].as_str());
                Table.Push(vec![
                    Id.map_or_else(|| vec![Dim(Locale.T(M::ValueNone))], Cell),
                    Cell(Display(&Item["ProviderModel"])),
                    StateCell(&Item["State"], Locale),
                ]);
            }
        }
        AppendTable(&mut Output, &Table, M::GatewayUsageNone, Locale, Limit);
        if Detail.is_none() && !Entries.is_empty() {
            Output.Blank().Append(Record(Value));
        }
        if Detail.is_none() {
            for Key in ["NextId", "NextSequence"] {
                Cursor(&mut Output, M::GatewayNext, Value.get(Key), Locale);
            }
        }
    }
    if let Some(Detail) = Detail {
        Output.Blank().Append(Detail);
    } else if Value.get("Items").is_none() {
        Output.Append(Record(Value));
    }
    Ok(Output)
}
