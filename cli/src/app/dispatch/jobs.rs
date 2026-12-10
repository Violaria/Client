//! Jobs, workflows and artifacts of one Session.
use super::{Invocation, requestFile, valid};
use crate::{
    app::commands::JobOperation,
    messages::Message as M,
    ports::{Command, HostCommand, JobCommand},
    transport::{Failure, Result},
};
use serde_json::{Value, json};

pub(super) async fn execute(
    invocation: &Invocation<'_>,
    operation: JobOperation,
) -> Result<Option<Value>> {
    let session = || invocation.text("session").map(str::to_owned);
    let id = || invocation.text("id").map(str::to_owned);
    match operation {
        JobOperation::Observe => {
            let view = invocation
                .client
                .request(Command::Job(JobCommand::Observe {
                    session: session()?,
                    id: id()?,
                    after: invocation.number("after", 0)?,
                }))
                .await?;
            valid("JobObservation", &view)?;
            Ok(Some(view))
        }
        JobOperation::Interact => {
            let value = requestFile(
                invocation.text("file")?,
                armillaryProtocol::LIMIT_JOB_INTERACTION_BYTES,
                "Job interaction",
            )
            .await?;
            valid("JobInteractionRequest", &value)?;
            let receipt = invocation
                .client
                .request(Command::Job(JobCommand::Interact {
                    session: session()?,
                    id: id()?,
                    request: Box::new(serde_json::from_value(value).expect("Validated request")),
                }))
                .await?;
            valid("JobInteractionReceipt", &receipt)?;
            Ok(Some(receipt))
        }
        JobOperation::WorkflowNodes => {
            let nodes = invocation
                .client
                .request(Command::Host(HostCommand::WorkflowNodes))
                .await?;
            valid("WorkflowNodeList", &nodes)?;
            Ok(Some(nodes))
        }
        JobOperation::WorkflowSignal => signal(invocation).await.map(Some),
        JobOperation::WorkflowCheck => {
            let request = requestFile(
                invocation.text("file")?,
                armillaryProtocol::LIMIT_REQUEST_BYTES,
                "Workflow draft check",
            )
            .await?;
            valid("WorkflowCheckRequest", &request)?;
            let result = invocation
                .client
                .request(Command::Host(HostCommand::CheckWorkflow(Box::new(
                    serde_json::from_value(request).expect("Validated workflow check"),
                ))))
                .await?;
            valid("WorkflowCheckResult", &result)?;
            Ok(Some(result))
        }
        JobOperation::WorkflowReconcile => reconcileActivity(invocation).await.map(Some),
        JobOperation::WorkflowActivity => activity(invocation).await,
        JobOperation::ArtifactExport => export(invocation).await,
        JobOperation::ArtifactImport => importAttachment(invocation).await,
        JobOperation::MediaList => listMedia(invocation).await,
        JobOperation::List => {
            let request = Command::Job(JobCommand::List {
                session: session()?,
                before: invocation
                    .optional("before")
                    .map(|_| invocation.number("before", 0))
                    .transpose()?,
            });
            present(invocation, JobView::List, request).await
        }
        JobOperation::Get => {
            let request = Command::Job(JobCommand::Get {
                session: session()?,
                id: id()?,
            });
            present(invocation, JobView::Detail, request).await
        }
        JobOperation::Notice => {
            let session = session()?;
            let id = id()?;
            let receipt = invocation
                .client
                .request(Command::Job(JobCommand::Notice {
                    session: session.clone(),
                    id: id.clone(),
                }))
                .await?;
            valid("SessionInput", &receipt)?;
            if receipt["sessionId"].as_str() != Some(&session)
                || receipt["source"]["kind"] != "jobNotice"
                || receipt["source"]["taskId"].as_str() != Some(&id)
            {
                return Err(Failure::new(
                    "protocol.identity",
                    "Unexpected Job notification",
                ));
            }
            Ok(Some(receipt))
        }
        JobOperation::Output => {
            let request = Command::Job(JobCommand::Output {
                session: session()?,
                id: id()?,
                after: invocation.number("after", 0)?,
            });
            present(invocation, JobView::Output, request).await
        }
        JobOperation::Cancel => {
            let request = Command::Job(JobCommand::Cancel {
                session: session()?,
                id: id()?,
            });
            present(invocation, JobView::Detail, request).await
        }
        JobOperation::WorkflowResume => {
            let request = Command::Job(JobCommand::ResumeWorkflow {
                session: session()?,
                id: id()?,
            });
            present(invocation, JobView::Settled, request).await
        }
        JobOperation::Reconcile => {
            let request = Command::Job(JobCommand::Reconcile {
                session: session()?,
                id: id()?,
                request: serde_json::from_value(
                    requestFile(
                        invocation.text("file")?,
                        armillaryProtocol::LIMIT_REQUEST_BYTES,
                        "Reconciliation request",
                    )
                    .await?,
                )
                .map_err(|error| Failure::new("argument.json", error.to_string()))?,
            });
            present(invocation, JobView::Detail, request).await
        }
    }
}
/// How a job response is shown in text mode.
#[derive(Clone, Copy, PartialEq, Eq)]
enum JobView {
    List,
    Output,
    Detail,
    /// A resumed workflow, followed on an embedded Host until it settles.
    Settled,
}
async fn signal(invocation: &Invocation<'_>) -> Result<Value> {
    let bytes = tokio::fs::read(invocation.text("file")?)
        .await
        .map_err(|error| Failure::new("argument.file", error.to_string()))?;
    let request = crate::waits::request(&bytes)?;
    let wait = invocation
        .client
        .request(Command::Job(JobCommand::SignalWorkflow {
            session: invocation.text("session")?.into(),
            id: invocation.text("id")?.into(),
            request: Box::new(request.clone()),
        }))
        .await?;
    crate::waits::validateResponse(&wait, &request)?;
    Ok(wait)
}
async fn reconcileActivity(invocation: &Invocation<'_>) -> Result<Value> {
    let request = requestFile(invocation.text("file")?, 131072, "Investigation request").await?;
    armillaryProtocol::validate("WorkflowReconcileRequest", &request)
        .map_err(|error| Failure::new("argument.json", error))?;
    let recorded = invocation
        .client
        .request(Command::Job(JobCommand::ReconcileWorkflowActivity {
            session: invocation.text("session")?.into(),
            id: invocation.text("id")?.into(),
            sequence: invocation.number("sequence", 0)?,
            request: Box::new(serde_json::from_value(request).expect("Validated request")),
        }))
        .await?;
    valid("WorkflowActivity", &recorded)?;
    Ok(recorded)
}
async fn activity(invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let path = invocation.text("path")?;
    let after = invocation.number("after", 0)?;
    let page = invocation
        .client
        .request(Command::Job(JobCommand::WorkflowActivity {
            session: invocation.text("session")?.into(),
            id: invocation.text("id")?.into(),
            path: path.into(),
            after,
        }))
        .await?;
    crate::activity::validate(&page, path, after)?;
    if invocation.jsonMode {
        return Ok(Some(page));
    }
    crate::output::line(crate::activity::render(&page, invocation.locale)?);
    Ok(None)
}
async fn listMedia(invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let page = invocation
        .client
        .listSessionMedia(invocation.text("session")?, invocation.optional("before"))
        .await?;
    if invocation.jsonMode {
        return Ok(Some(json!(page)));
    }
    let mut table = crate::present::Table::new([
        invocation.locale.t(M::ArtifactId),
        invocation.locale.t(M::MediaType),
        invocation.locale.t(M::FieldOutputBytes),
    ]);
    for artifact in page.items {
        table.push(vec![
            vec![crate::present::plain(artifact.id)],
            vec![crate::present::plain(artifact.mediaType)],
            vec![crate::present::plain(artifact.size)],
        ]);
    }
    let mut output = crate::present::Text::default();
    output.rows(table.rows(None));
    if let Some(cursor) = page.nextBefore {
        output.line(format!("--before {cursor}"));
    }
    crate::output::show(&output);
    Ok(None)
}
async fn importAttachment(invocation: &Invocation<'_>) -> Result<Option<Value>> {
    use armillaryProtocol::LIMIT_MEDIA_ATTACHMENT_BYTES;
    use tokio::io::AsyncReadExt;
    let path = invocation.text("file")?;
    let failed = |error: std::io::Error| Failure::new("file.read", error.to_string());
    let metadata = tokio::fs::metadata(path).await.map_err(failed)?;
    if !metadata.is_file() {
        return Err(Failure::new(
            "file.read",
            "Media attachment must be a regular file",
        ));
    }
    let overLimit = || {
        Failure::new(
            "attachment.limit",
            "Media attachment exceeds its byte limit",
        )
    };
    if metadata.len() > LIMIT_MEDIA_ATTACHMENT_BYTES {
        return Err(overLimit());
    }
    let mut bytes = Vec::new();
    tokio::fs::File::open(path)
        .await
        .map_err(failed)?
        .take(LIMIT_MEDIA_ATTACHMENT_BYTES + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(failed)?;
    if bytes.len() as u64 > LIMIT_MEDIA_ATTACHMENT_BYTES {
        return Err(overLimit());
    }
    let artifact = invocation
        .client
        .importSessionAttachment(invocation.text("session")?, bytes)
        .await?;
    if invocation.jsonMode {
        return Ok(Some(json!(artifact)));
    }
    crate::output::line(
        invocation
            .locale
            .t(M::ArtifactImported { id: &artifact.id }),
    );
    Ok(None)
}

async fn export(invocation: &Invocation<'_>) -> Result<Option<Value>> {
    use std::io::Write;
    let bytes = invocation
        .client
        .artifact(invocation.text("session")?, invocation.text("id")?)
        .await?;
    let path = invocation.text("file")?;
    let failed = |error: std::io::Error| Failure::new("file.export", error.to_string());
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(failed)?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(failed)?;
    if invocation.jsonMode {
        return Ok(Some(json!({"path":path,"bytes":bytes.len()})));
    }
    crate::output::line(invocation.locale.t(M::ArtifactSaved { path }));
    Ok(None)
}
async fn present(
    invocation: &Invocation<'_>,
    view: JobView,
    request: Command,
) -> Result<Option<Value>> {
    let mut response = invocation.client.request(request).await?;
    if view == JobView::Settled && invocation.client.isLocal() {
        response = settleLocalWorkflow(invocation, response).await?;
    }
    if invocation.jsonMode {
        return Ok(Some(response));
    }
    let locale = invocation.locale;
    let text = match view {
        JobView::List => {
            valid("JobList", &response)?;
            crate::output::show(&crate::views::jobs(
                locale,
                &response,
                crate::output::columns(),
            )?);
            return Ok(None);
        }
        JobView::Output => crate::effects::jobOutput(&response, locale)?,
        JobView::Detail | JobView::Settled => {
            valid("JobView", &response)?;
            crate::effects::job(&response, locale)?
        }
    };
    crate::output::line(&text);
    if let Some(cursor) = response["nextCursor"].as_str() {
        crate::output::line(format_args!("{}: {cursor}", locale.t(M::JobOutputCursor)));
    }
    Ok(None)
}
/// An embedded Host lives for this command, so it stays alive until the
/// resumed workflow settles; Ctrl-C interrupts it at a checkpoint.
async fn settleLocalWorkflow(invocation: &Invocation<'_>, mut job: Value) -> Result<Value> {
    while matches!(job["summary"]["state"].as_str(), Some("queued" | "running")) {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => break,
            _ = tokio::time::sleep(std::time::Duration::from_millis(100)) => {}
        }
        job = invocation
            .client
            .request(Command::Job(JobCommand::Get {
                session: invocation.text("session")?.into(),
                id: invocation.text("id")?.into(),
            }))
            .await?;
    }
    Ok(job)
}
