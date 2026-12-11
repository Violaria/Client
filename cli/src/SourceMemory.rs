//! Source management and explicit client relay; no inference or indexing in UI.
use crate::{
    Locale,
    Messages::Message as M,
    Ports::{ClientPort, Command, ConfigCommand, SessionCommand, SourceMemoryCommand},
    Registry::MemoryOperation,
    Transport::{Failure, Result},
};
use ArmillaryProtocol::{MemorySourceVersion, RunRequest, ValidateDocument};
use clap::{ArgMatches, Command as Cli};
use serde_json::{Value, json};
use std::{io::Read, path::Path, time::Duration};

pub fn Cli(Locale: &Locale) -> Cli {
    crate::App::Arguments::Noun(Locale, "Memory")
}
fn Value<'a>(Arguments: &'a ArgMatches, Name: &str) -> Result<&'a str> {
    Arguments
        .get_one::<String>(Name)
        .map(String::as_str)
        .ok_or_else(|| Failure::New("Argument.Required", Name))
}
fn Number(Arguments: &ArgMatches, Name: &str) -> Result<u64> {
    Value(Arguments, Name)?
        .parse()
        .map_err(|_| Failure::New("Argument.Number", "Invalid unsigned decimal number"))
}
fn Access(Arguments: &ArgMatches) -> Result<Value> {
    Ok(
        json!({"Archive":{"Id":Value(Arguments,"Archive")?,"Revision":Number(Arguments,"Revision")?},"WorkspaceId":Value(Arguments,"Workspace")?}),
    )
}
fn TextFile(Path: &str, Limit: usize) -> Result<String> {
    let mut Bytes = vec![];
    std::fs::File::open(Path)
        .and_then(|File| File.take(Limit as u64 + 1).read_to_end(&mut Bytes))
        .map_err(|_| Failure::New("File.Read", "Cannot read input file"))?;
    if Bytes.len() > Limit {
        return Err(Failure::New(
            "File.Limit",
            "Input file exceeds operation limit",
        ));
    }
    String::from_utf8(Bytes).map_err(|_| Failure::New("File.Utf8", "Input must be UTF-8"))
}
fn JsonFile(Path: &str) -> Result<Value> {
    serde_json::from_str(&TextFile(Path, 16_777_216)?)
        .map_err(|_| Failure::New("File.Json", "Input must be JSON"))
}
async fn Call(Port: &ClientPort, Operation: MemoryOperation, Input: Value) -> Result<Value> {
    // Management variants contain the complete embedded Host dispatch future.
    // Keep that state on the heap rather than multiplying it across CLI arms.
    Box::pin(Port.Request(Command::SourceMemory(SourceMemoryCommand {
        Operation,
        Input,
    })))
    .await
}
fn With(Base: &Value, Key: &str, Value: Value) -> Value {
    let mut Out = Base.clone();
    Out[Key] = Value;
    Out
}
pub enum Output {
    Data(Value),
    Run {
        Session: String,
        Run: Value,
        Cursor: u64,
        Detach: bool,
    },
}
async fn Latest(Port: &ClientPort, Base: &Value, Id: &str) -> Result<MemorySourceVersion> {
    let mut After = None::<String>;
    loop {
        let Page = Call(
            Port,
            MemoryOperation::SourcesList,
            With(
                Base,
                "Page",
                match &After {
                    Some(Id) => json!({"Limit":100,"AfterId":Id}),
                    None => json!({"Limit":100}),
                },
            ),
        )
        .await?;
        let Items: Vec<MemorySourceVersion> = serde_json::from_value(Page["Items"].clone())
            .map_err(|_| Failure::New("Protocol.Invalid", "Invalid source inventory"))?;
        for Item in Items {
            if Item.Source.SourceId == Id {
                return Ok(Item);
            }
            if Item.Source.SourceId.as_str() > Id {
                return Err(Failure::New("Memory.SourceMissing", "Source not found"));
            }
        }
        let Next = Page["NextAfterId"].as_str().map(str::to_owned);
        if Next.is_none() {
            return Err(Failure::New("Memory.SourceMissing", "Source not found"));
        }
        if Next <= After {
            return Err(Failure::New(
                "Protocol.Invalid",
                "Source page did not advance",
            ));
        }
        After = Next;
    }
}
async fn AwaitQuery(Port: &ClientPort, Base: &Value, Id: &str) -> Result<Value> {
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let Status = Call(
                Port,
                MemoryOperation::QueriesStatus,
                With(Base, "QueryId", json!(Id)),
            )
            .await?;
            match Status["State"].as_str() {
                Some("Ready") => {
                    return Call(
                        Port,
                        MemoryOperation::QueriesPage,
                        With(Base, "Page", json!({"QueryId":Id,"Offset":0,"Limit":100})),
                    )
                    .await;
                }
                Some("Failed" | "Cancelled") => return Ok(Status),
                _ => {}
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    })
    .await
    .map_err(|_| {
        Failure::New(
            "Memory.Pending",
            format!("Query {Id} is still pending; inspect queries/status with the same ID"),
        )
    })?
}
pub async fn Execute(Port: &ClientPort, Noun: &ArgMatches, Scope: &str) -> Result<Output> {
    Box::pin(ExecuteInner(Port, Noun, Scope)).await
}
async fn ExecuteInner(Port: &ClientPort, Noun: &ArgMatches, Scope: &str) -> Result<Output> {
    let (Operation, Arguments) = Noun
        .subcommand()
        .ok_or_else(|| Failure::New("Argument.Required", "Memory operation is required"))?;
    if Operation == "Archives" {
        return Ok(Output::Data(
            Port.Request(Command::Config(ConfigCommand::List(
                crate::Registry::ConfigurationKind::MemoryArchives
                    .Name()
                    .into(),
            )))
            .await?,
        ));
    }
    if Operation == "Call" {
        return Ok(Output::Data(
            Call(
                Port,
                MemoryOperation::Named(Value(Arguments, "Operation")?).ok_or_else(|| {
                    Failure::New("Memory.OperationNotFound", "Unknown memory operation")
                })?,
                JsonFile(Value(Arguments, "File")?)?,
            )
            .await?,
        ));
    }
    let Base = Access(Arguments)?;
    if Operation == "Relay" {
        return Relay(Port, Arguments, &Base, Scope).await;
    }
    let Output=match Operation {
        "Sources"=>{let mut Page=json!({"Limit":Number(Arguments,"Limit")?});if let Some(Id)=Arguments.get_one::<String>("After"){Page["AfterId"]=json!(Id);}Call(Port,MemoryOperation::SourcesList,With(&Base,"Page",Page)).await?},
        "Status"=>{
            let (Captures,Indexes)=tokio::try_join!(Call(Port,MemoryOperation::CapturesList,Base.clone()),Call(Port,MemoryOperation::IndexesList,Base.clone()))?;
            let Grants=if crate::Registry::Feature::SourceMemoryFederation.ProvidedBy(&Port.Discover().await?){Some(Call(Port,MemoryOperation::FederationGrantsList,Base).await?)}else{None};
            json!({"Captures":Captures,"Indexes":Indexes,"Grants":Grants})
        },
        "Read"=>{let Source=Latest(Port,&Base,Value(Arguments,"Source")?).await?;Call(Port,MemoryOperation::SourcesRead,With(&Base,"Source",json!(Source.Source))).await?},
        "Import"=>Call(Port,MemoryOperation::SourcesImport,With(&Base,"Source",json!({"OperationId":Value(Arguments,"Key")?,"SourceId":Value(Arguments,"Source")?,"ExpectedRevision":Number(Arguments,"Expected")?,"Actor":"User","Provenance":{"Kind":"Document","RecordId":Value(Arguments,"Source")?},"MediaType":if Value(Arguments,"File")?.ends_with(".md"){"text/markdown"}else{"text/plain"},"Content":TextFile(Value(Arguments,"File")?,2_097_152)?}))).await?,
        "Delete"=>Call(Port,MemoryOperation::SourcesDelete,With(&Base,"Source",json!({"OperationId":Value(Arguments,"Key")?,"SourceId":Value(Arguments,"Source")?,"ExpectedRevision":Number(Arguments,"Expected")?}))).await?,
        "Search"=>{let Plan=if let Some(Path)=Arguments.get_one::<String>("PlanFile"){JsonFile(Path)?}else{json!({"LexicalCandidates":50,"DenseCandidates":0,"ResultLimit":20,"RankConstant":60,"LexicalWeight":1,"DenseWeight":0,"VectorFailure":"Error","RerankFailure":"Error","RerankCandidates":0,"ExpandParent":true,"NeighborChunks":0,"MaxEvidenceBytes":8192})};
            let Recall=Call(Port,MemoryOperation::QueriesRecall,With(&Base,"Recall",json!({"OperationId":Arguments.get_one::<String>("Key").cloned().unwrap_or_else(||uuid::Uuid::new_v4().to_string()),"Query":Value(Arguments,"Query")?,"Plan":Plan}))).await?;
            AwaitQuery(Port,&Base,Recall["Id"].as_str().ok_or_else(||Failure::New("Protocol.Invalid","Missing query ID"))?).await?
        },
        "Page"=>Call(Port,MemoryOperation::QueriesPage,With(&Base,"Page",json!({"QueryId":Value(Arguments,"QueryId")?,"Offset":Number(Arguments,"Offset")?,"Limit":Number(Arguments,"Limit")?}))).await?,
        "Rebuild"=>{let Job=Call(Port,MemoryOperation::IndexesRebuild,With(&Base,"Rebuild",JsonFile(Value(Arguments,"File")?)?)).await?;
            if Port.IsLocal(){let Id=Job["Id"].as_str().ok_or_else(||Failure::New("Protocol.Invalid","Missing generation ID"))?;tokio::time::timeout(Duration::from_secs(60),async{loop{let List=Call(Port,MemoryOperation::IndexesList,Base.clone()).await?;if let Some(Item)=List["Items"].as_array().and_then(|Items|Items.iter().find(|Candidate|Candidate["Id"]==Id))&&matches!(Item["State"].as_str(),Some("Ready"|"Failed"|"Cancelled")){break Ok(Item.clone());}tokio::time::sleep(Duration::from_millis(150)).await;}}).await.map_err(|_|Failure::New("Memory.Pending",format!("Generation {Id} is still pending")))??}else{Job}},
        "Inspect"=>Call(Port,MemoryOperation::IndexesInspect,Base).await?,
        "Cleanup"=>Call(Port,MemoryOperation::IndexesCleanup,Base).await?,
        _=>return Err(Failure::New("Argument.Command","Unknown memory operation")),
    };
    Ok(Output::Data(Output))
}
async fn Relay(
    Target: &ClientPort,
    Arguments: &ArgMatches,
    Base: &Value,
    Scope: &str,
) -> Result<Output> {
    if Target.IsLocal() && Arguments.get_flag("Detach") {
        return Err(Failure::New(
            "Argument.LocalDetach",
            "Embedded contribution Run cannot detach",
        ));
    }
    let RunRequest = Arguments
        .get_one::<String>("RunFile")
        .map(|Path| {
            let Document = JsonFile(Path)?;
            ValidateDocument("RunRequest", &Document)
                .map_err(|Error| Failure::New("Request.Invalid", Error))?;
            serde_json::from_value::<RunRequest>(Document)
                .map_err(|_| Failure::New("Request.Invalid", "Invalid Run request"))
        })
        .transpose()?;
    if RunRequest
        .as_ref()
        .is_some_and(|Request| Request.Workflow.is_some() || Request.Compaction.is_some())
    {
        return Err(Failure::New(
            "Memory.ContributionScope",
            "Transient contribution requires a conversational Run",
        ));
    }
    let Source = if let Some(Config) = Arguments.get_one::<String>("FromLocal") {
        ClientPort::Local(Path::new(Config)).await?
    } else {
        ClientPort::ConnectRemote(
            Value(Arguments, "FromServer")?,
            Path::new(Value(Arguments, "FromTokenFile")?),
        )
        .await?
    };
    let Result=async{
        let Packet=Call(&Source,MemoryOperation::FederationExport,json!({"Archive":{"Id":Value(Arguments,"FromArchive")?,"Revision":Number(Arguments,"FromRevision")?},"WorkspaceId":Value(Arguments,"FromWorkspace")?,"GrantId":Value(Arguments,"Grant")?,"OperationId":Value(Arguments,"Key")?})).await?;
        let Transient=Packet["Payload"]["Mode"]=="Transient";
        if !Transient&&RunRequest.is_some() || Transient&&Target.IsLocal()&&RunRequest.is_none(){return Err(Failure::New("Memory.ContributionScope","Embedded transient relay needs --run-file; durable relay cannot start a contribution Run"));}
        let Receipt=Call(Target,MemoryOperation::FederationReceive,With(Base,"Packet",Packet.clone())).await?;
        if let Some(Request)=RunRequest {
            if Receipt["State"]!="Ready"{return Err(Failure::New("Memory.ContributionUnavailable","Received contribution is not ready"));}
            let Session=Packet["Payload"]["SessionId"].as_str().ok_or_else(||Failure::New("Protocol.Invalid","Missing receiving Session"))?;
            let Key=Packet["Payload"]["SubmissionKey"].as_str().ok_or_else(||Failure::New("Protocol.Invalid","Missing submission key"))?;
            let Snapshot=Target.Request(Command::Session(SessionCommand::Snapshot(Session.into()))).await?;
            let Cursor=crate::Transport::ValidateSnapshot(&Snapshot,Session)?;
            let Submission=crate::App::Submission::Submission::Open(&crate::App::Submission::StateDirectory()?,Scope,Session)?;
            let Pending=Submission.Prepare(Request,Some(Key.into()))?;
            let Run=Submission.Submit(Target,&Pending).await?;
            Ok(Output::Run{Session:Session.into(),Run,Cursor,Detach:Arguments.get_flag("Detach")})
        }else{Ok(Output::Data(Receipt))}
    }.await;
    Source.Shutdown().await;
    Result
}

/// The text of a memory response. Responses of many operations pass through
/// here, so each object is recognised by the fields that identify its type and
/// then read as that type: its required fields must be present.
pub fn Format(Value: &Value, Locale: &Locale) -> Result<String> {
    Ok(crate::Views::Resources::SourceMemory(Value, Locale, None)?.Unstyled())
}

/// The text of a `SourceMemoryContext`.
pub fn Context(Value: &Value, Locale: &Locale) -> Result<Option<String>> {
    let Some(Frozen) = crate::Context::Admitted::<ArmillaryProtocol::SourceMemoryContext>(
        "SourceMemoryContext",
        Value,
    )?
    else {
        return Ok(None);
    };
    let mut Lines = vec![Locale.T(M::SourceMemoryFrozen { Run: &Frozen.RunId })];
    for Recall in Frozen.Recalls {
        Lines.push(format!(
            "{} · {}",
            Recall.Memory,
            Locale.State(&Recall.State)
        ));
        // A recall that read no index reports no watermarks; they show as zero.
        Lines.push(Locale.T(M::SourceMemoryWatermarks {
            Source: &Recall.SourceWatermark.unwrap_or_default().to_string(),
            Index: &Recall.IndexWatermark.unwrap_or_default().to_string(),
        }));
        for Stage in Recall.Stages {
            Lines.push(Locale.T(M::SourceMemoryStage {
                Stage: &Stage.Name,
                State: &Locale.State(&crate::Wire::Name(&Stage.State)?),
                // A stage that ran normally gives no reason.
                Reason: Stage.Reason.as_deref().unwrap_or(""),
            }));
        }
        for Selection in Recall.Selections {
            Lines.push(format!(
                "{}/{} · {}@{} · {}–{}",
                Selection.Citation.Source.Space.Authority,
                Selection.Citation.Source.Space.SpaceId,
                Selection.Citation.Source.SourceId,
                Selection.Citation.Source.Revision,
                Selection.Citation.Range.Start,
                Selection.Citation.Range.End
            ));
        }
    }
    // The schema leaves contributions optional: a Run may have received none.
    for Contribution in Frozen.Contributions.unwrap_or_default() {
        Lines.push(Locale.T(M::SourceMemoryContribution {
            Grant: &Contribution.GrantId,
            Sources: &Contribution.Sources.len().to_string(),
            Policy: &Contribution.Disconnect,
        }));
    }
    Ok(Some(Lines.join("\n")))
}
