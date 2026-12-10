//! An explicitly selected Host Session supplies Escapement workflows.
use super::Invocation;
use crate::{
    ports::{Command, JobCommand, SessionCommand},
    transport::{Failure, Result},
    wire,
};
use armillaryProtocol::{ModelCallTool, RunRequest, WorkflowRunInput};
use serde_json::{Value, json};
pub(super) fn definition() -> ModelCallTool {
    ModelCallTool { name:"Workflow".into(),description:"Start a workflow from the pinned catalog of the selected remote Host Session, with operator approval.".into(),
        inputSchema:json!({"type":"object","required":["workflow","input"],"additionalProperties":false,
            "properties":{"workflow":{"type":"string"},"input":{}}}) }
}
pub(super) fn selected<'a>(inv: &'a Invocation<'_>) -> Result<&'a str> {
    inv.arguments
        .get_one::<String>("session")
        .and(inv.session)
        .ok_or_else(|| {
            Failure::new(
                "argument.session",
                "Select the Host Session with project open --session",
            )
        })
}
pub(super) async fn workflows(inv: &Invocation<'_>) -> Result<Value> {
    let session = selected(inv)?;
    let snapshot = inv
        .client
        .request(Command::Session(SessionCommand::Snapshot(session.into())))
        .await?;
    let jobs = inv
        .client
        .request(Command::Job(JobCommand::List {
            session: session.into(),
            before: None,
        }))
        .await?;
    crate::transport::validateSnapshot(&snapshot, session)?;
    let config: armillaryProtocol::SessionSnapshot = wire::decode(&snapshot["configSnapshot"])?;
    let catalog: Vec<_> = config
        .workflowDefinitions
        .into_iter()
        .flatten()
        .map(|(name, _)| name)
        .collect();
    let page: armillaryProtocol::JobList = wire::decode(&jobs)?;
    let running: Vec<_> = page
        .items
        .into_iter()
        .filter(|job| job.kind == "workflow")
        .collect();
    Ok(
        json!({"hostSession":session,"workflows":catalog,"jobs":running,"nextCursor":page.nextCursor}),
    )
}
pub(super) async fn submit(inv: &Invocation<'_>, args: &Value, key: String) -> Result<Value> {
    let session = selected(inv)?;
    armillaryProtocol::validate("WorkflowRunInput", args)
        .map_err(|e| Failure::new("argument.workflow", e))?;
    let workflow: WorkflowRunInput = wire::decode(args)?;
    let request = RunRequest {
        input: workflow.workflow.clone(),
        workflow: Some(workflow),
        attemptOf: None,
        skill: None,
        compaction: None,
        controls: None,
        attachments: None,
        compactionWindow: None,
    };
    inv.client
        .request(Command::Session(SessionCommand::Start {
            session: session.into(),
            key,
            request: Box::new(request),
        }))
        .await
}
