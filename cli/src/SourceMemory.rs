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

pub fn cli(locale: &Locale) -> Cli {
    crate::App::Arguments::noun(locale, "memory")
}
fn value<'a>(arguments: &'a ArgMatches, name: &str) -> Result<&'a str> {
    arguments
        .get_one::<String>(name)
        .map(String::as_str)
        .ok_or_else(|| Failure::new("argument.required", name))
}
fn number(arguments: &ArgMatches, name: &str) -> Result<u64> {
    value(arguments, name)?
        .parse()
        .map_err(|_| Failure::new("argument.number", "Invalid unsigned decimal number"))
}
fn access(arguments: &ArgMatches) -> Result<Value> {
    Ok(
        json!({"archive":{"id":value(arguments,"archive")?,"revision":number(arguments,"revision")?},"workspaceId":value(arguments,"workspace")?}),
    )
}
fn textFile(path: &str, limit: usize) -> Result<String> {
    let mut bytes = vec![];
    std::fs::File::open(path)
        .and_then(|file| file.take(limit as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| Failure::new("file.read", "Cannot read input file"))?;
    if bytes.len() > limit {
        return Err(Failure::new(
            "file.limit",
            "Input file exceeds operation limit",
        ));
    }
    String::from_utf8(bytes).map_err(|_| Failure::new("file.utf8", "Input must be UTF-8"))
}
fn jsonFile(path: &str) -> Result<Value> {
    serde_json::from_str(&textFile(path, 16_777_216)?)
        .map_err(|_| Failure::new("file.json", "Input must be JSON"))
}
async fn call(port: &ClientPort, operation: MemoryOperation, input: Value) -> Result<Value> {
    // Management variants contain the complete embedded Host dispatch future.
    // Keep that state on the heap rather than multiplying it across CLI arms.
    Box::pin(port.request(Command::SourceMemory(SourceMemoryCommand {
        operation,
        input,
    })))
    .await
}
fn with(base: &Value, key: &str, value: Value) -> Value {
    let mut out = base.clone();
    out[key] = value;
    out
}
pub enum Output {
    Data(Value),
    Run {
        session: String,
        run: Value,
        cursor: u64,
        detach: bool,
    },
}
async fn latest(port: &ClientPort, base: &Value, id: &str) -> Result<MemorySourceVersion> {
    let mut after = None::<String>;
    loop {
        let page = call(
            port,
            MemoryOperation::SourcesList,
            with(
                base,
                "page",
                match &after {
                    Some(id) => json!({"limit":100,"afterId":id}),
                    None => json!({"limit":100}),
                },
            ),
        )
        .await?;
        let items: Vec<MemorySourceVersion> = serde_json::from_value(page["items"].clone())
            .map_err(|_| Failure::new("protocol.invalid", "Invalid source inventory"))?;
        for item in items {
            if item.source.sourceId == id {
                return Ok(item);
            }
            if item.source.sourceId.as_str() > id {
                return Err(Failure::new("memory.sourceMissing", "Source not found"));
            }
        }
        let next = page["nextAfterId"].as_str().map(str::to_owned);
        if next.is_none() {
            return Err(Failure::new("memory.sourceMissing", "Source not found"));
        }
        if next <= after {
            return Err(Failure::new(
                "protocol.invalid",
                "Source page did not advance",
            ));
        }
        after = next;
    }
}
async fn awaitQuery(port: &ClientPort, base: &Value, id: &str) -> Result<Value> {
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let status = call(
                port,
                MemoryOperation::QueriesStatus,
                with(base, "queryId", json!(id)),
            )
            .await?;
            match status["state"].as_str() {
                Some("ready") => {
                    return call(
                        port,
                        MemoryOperation::QueriesPage,
                        with(base, "page", json!({"queryId":id,"offset":0,"limit":100})),
                    )
                    .await;
                }
                Some("failed" | "cancelled") => return Ok(status),
                _ => {}
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    })
    .await
    .map_err(|_| {
        Failure::new(
            "memory.pending",
            format!("Query {id} is still pending; inspect queries/status with the same ID"),
        )
    })?
}
pub async fn execute(port: &ClientPort, noun: &ArgMatches, scope: &str) -> Result<Output> {
    Box::pin(executeInner(port, noun, scope)).await
}
async fn executeInner(port: &ClientPort, noun: &ArgMatches, scope: &str) -> Result<Output> {
    let (operation, arguments) = noun
        .subcommand()
        .ok_or_else(|| Failure::new("argument.required", "Memory operation is required"))?;
    if operation == "archives" {
        return Ok(Output::Data(
            port.request(Command::Config(ConfigCommand::List(
                crate::Registry::ConfigurationKind::MemoryArchives
                    .name()
                    .into(),
            )))
            .await?,
        ));
    }
    if operation == "call" {
        return Ok(Output::Data(
            call(
                port,
                MemoryOperation::named(value(arguments, "operation")?).ok_or_else(|| {
                    Failure::new("memory.operationNotFound", "Unknown memory operation")
                })?,
                jsonFile(value(arguments, "file")?)?,
            )
            .await?,
        ));
    }
    let base = access(arguments)?;
    if operation == "relay" {
        return relay(port, arguments, &base, scope).await;
    }
    let output=match operation {
        "sources"=>{let mut page=json!({"limit":number(arguments,"limit")?});if let Some(id)=arguments.get_one::<String>("after"){page["afterId"]=json!(id);}call(port,MemoryOperation::SourcesList,with(&base,"page",page)).await?},
        "status"=>{
            let (captures,indexes)=tokio::try_join!(call(port,MemoryOperation::CapturesList,base.clone()),call(port,MemoryOperation::IndexesList,base.clone()))?;
            let grants=if crate::Registry::Feature::SourceMemoryFederation.providedBy(&port.discover().await?){Some(call(port,MemoryOperation::FederationGrantsList,base).await?)}else{None};
            json!({"captures":captures,"indexes":indexes,"grants":grants})
        },
        "read"=>{let source=latest(port,&base,value(arguments,"source")?).await?;call(port,MemoryOperation::SourcesRead,with(&base,"source",json!(source.source))).await?},
        "import"=>call(port,MemoryOperation::SourcesImport,with(&base,"source",json!({"operationId":value(arguments,"key")?,"sourceId":value(arguments,"source")?,"expectedRevision":number(arguments,"expected")?,"actor":"user","provenance":{"kind":"document","recordId":value(arguments,"source")?},"mediaType":if value(arguments,"file")?.ends_with(".md"){"text/markdown"}else{"text/plain"},"content":textFile(value(arguments,"file")?,2_097_152)?}))).await?,
        "delete"=>call(port,MemoryOperation::SourcesDelete,with(&base,"source",json!({"operationId":value(arguments,"key")?,"sourceId":value(arguments,"source")?,"expectedRevision":number(arguments,"expected")?}))).await?,
        "search"=>{let plan=if let Some(path)=arguments.get_one::<String>("planFile"){jsonFile(path)?}else{json!({"lexicalCandidates":50,"denseCandidates":0,"resultLimit":20,"rankConstant":60,"lexicalWeight":1,"denseWeight":0,"vectorFailure":"error","rerankFailure":"error","rerankCandidates":0,"expandParent":true,"neighborChunks":0,"maxEvidenceBytes":8192})};
            let recall=call(port,MemoryOperation::QueriesRecall,with(&base,"recall",json!({"operationId":arguments.get_one::<String>("key").cloned().unwrap_or_else(||uuid::Uuid::new_v4().to_string()),"query":value(arguments,"query")?,"plan":plan}))).await?;
            awaitQuery(port,&base,recall["id"].as_str().ok_or_else(||Failure::new("protocol.invalid","Missing query ID"))?).await?
        },
        "page"=>call(port,MemoryOperation::QueriesPage,with(&base,"page",json!({"queryId":value(arguments,"queryId")?,"offset":number(arguments,"offset")?,"limit":number(arguments,"limit")?}))).await?,
        "rebuild"=>{let job=call(port,MemoryOperation::IndexesRebuild,with(&base,"rebuild",jsonFile(value(arguments,"file")?)?)).await?;
            if port.isLocal(){let id=job["id"].as_str().ok_or_else(||Failure::new("protocol.invalid","Missing generation ID"))?;tokio::time::timeout(Duration::from_secs(60),async{loop{let list=call(port,MemoryOperation::IndexesList,base.clone()).await?;if let Some(item)=list["items"].as_array().and_then(|items|items.iter().find(|candidate|candidate["id"]==id))&&matches!(item["state"].as_str(),Some("ready"|"failed"|"cancelled")){break Ok(item.clone());}tokio::time::sleep(Duration::from_millis(150)).await;}}).await.map_err(|_|Failure::new("memory.pending",format!("Generation {id} is still pending")))??}else{job}},
        "inspect"=>call(port,MemoryOperation::IndexesInspect,base).await?,
        "cleanup"=>call(port,MemoryOperation::IndexesCleanup,base).await?,
        _=>return Err(Failure::new("argument.command","Unknown memory operation")),
    };
    Ok(Output::Data(output))
}
async fn relay(
    target: &ClientPort,
    arguments: &ArgMatches,
    base: &Value,
    scope: &str,
) -> Result<Output> {
    if target.isLocal() && arguments.get_flag("detach") {
        return Err(Failure::new(
            "argument.localDetach",
            "Embedded contribution Run cannot detach",
        ));
    }
    let runRequest = arguments
        .get_one::<String>("runFile")
        .map(|path| {
            let document = jsonFile(path)?;
            ValidateDocument("RunRequest", &document)
                .map_err(|error| Failure::new("request.invalid", error))?;
            serde_json::from_value::<RunRequest>(document)
                .map_err(|_| Failure::new("request.invalid", "Invalid Run request"))
        })
        .transpose()?;
    if runRequest
        .as_ref()
        .is_some_and(|request| request.workflow.is_some() || request.compaction.is_some())
    {
        return Err(Failure::new(
            "memory.contributionScope",
            "Transient contribution requires a conversational Run",
        ));
    }
    let source = if let Some(config) = arguments.get_one::<String>("fromLocal") {
        ClientPort::local(Path::new(config)).await?
    } else {
        ClientPort::remote(
            value(arguments, "fromServer")?,
            Path::new(value(arguments, "fromTokenFile")?),
        )
        .await?
    };
    let result=async{
        let packet=call(&source,MemoryOperation::FederationExport,json!({"archive":{"id":value(arguments,"fromArchive")?,"revision":number(arguments,"fromRevision")?},"workspaceId":value(arguments,"fromWorkspace")?,"grantId":value(arguments,"grant")?,"operationId":value(arguments,"key")?})).await?;
        let transient=packet["payload"]["mode"]=="transient";
        if !transient&&runRequest.is_some() || transient&&target.isLocal()&&runRequest.is_none(){return Err(Failure::new("memory.contributionScope","Embedded transient relay needs --run-file; durable relay cannot start a contribution Run"));}
        let receipt=call(target,MemoryOperation::FederationReceive,with(base,"packet",packet.clone())).await?;
        if let Some(request)=runRequest {
            if receipt["state"]!="ready"{return Err(Failure::new("memory.contributionUnavailable","Received contribution is not ready"));}
            let session=packet["payload"]["sessionId"].as_str().ok_or_else(||Failure::new("protocol.invalid","Missing receiving Session"))?;
            let key=packet["payload"]["submissionKey"].as_str().ok_or_else(||Failure::new("protocol.invalid","Missing submission key"))?;
            let snapshot=target.request(Command::Session(SessionCommand::Snapshot(session.into()))).await?;
            let cursor=crate::Transport::validateSnapshot(&snapshot,session)?;
            let submission=crate::App::Submission::Submission::open(&crate::App::Submission::stateDirectory()?,scope,session)?;
            let pending=submission.prepare(request,Some(key.into()))?;
            let run=submission.submit(target,&pending).await?;
            Ok(Output::Run{session:session.into(),run,cursor,detach:arguments.get_flag("detach")})
        }else{Ok(Output::Data(receipt))}
    }.await;
    source.shutdown().await;
    result
}

/// The text of a memory response. Responses of many operations pass through
/// here, so each object is recognised by the fields that identify its type and
/// then read as that type: its required fields must be present.
pub fn format(value: &Value, locale: &Locale) -> Result<String> {
    Ok(crate::Views::Resources::sourceMemory(value, locale, None)?.unstyled())
}

/// The text of a `SourceMemoryContext`.
pub fn context(value: &Value, locale: &Locale) -> Result<Option<String>> {
    let Some(frozen) = crate::Context::admitted::<ArmillaryProtocol::SourceMemoryContext>(
        "SourceMemoryContext",
        value,
    )?
    else {
        return Ok(None);
    };
    let mut lines = vec![locale.t(M::SourceMemoryFrozen { run: &frozen.runId })];
    for recall in frozen.recalls {
        lines.push(format!(
            "{} · {}",
            recall.memory,
            locale.state(&recall.state)
        ));
        // A recall that read no index reports no watermarks; they show as zero.
        lines.push(locale.t(M::SourceMemoryWatermarks {
            source: &recall.sourceWatermark.unwrap_or_default().to_string(),
            index: &recall.indexWatermark.unwrap_or_default().to_string(),
        }));
        for stage in recall.stages {
            lines.push(locale.t(M::SourceMemoryStage {
                stage: &stage.name,
                state: &locale.state(&crate::Wire::name(&stage.state)?),
                // A stage that ran normally gives no reason.
                reason: stage.reason.as_deref().unwrap_or(""),
            }));
        }
        for selection in recall.selections {
            lines.push(format!(
                "{}/{} · {}@{} · {}–{}",
                selection.citation.source.space.authority,
                selection.citation.source.space.spaceId,
                selection.citation.source.sourceId,
                selection.citation.source.revision,
                selection.citation.range.start,
                selection.citation.range.end
            ));
        }
    }
    // The schema leaves contributions optional: a Run may have received none.
    for contribution in frozen.contributions.unwrap_or_default() {
        lines.push(locale.t(M::SourceMemoryContribution {
            grant: &contribution.grantId,
            sources: &contribution.sources.len().to_string(),
            policy: &contribution.disconnect,
        }));
    }
    Ok(Some(lines.join("\n")))
}
