//! Jobs, workflows and artifacts of one Session.
use super::{Invocation, RequestFile, Valid};
use crate::{
    App::Commands::JobOperation,
    Messages::Message as M,
    Ports::{Command, HostCommand, JobCommand},
    Transport::{Failure, Result},
};
use serde_json::{Value, json};

pub(super) async fn Execute(
    Invocation: &Invocation<'_>,
    Operation: JobOperation,
) -> Result<Option<Value>> {
    let Session = || Invocation.Text("Session").map(str::to_owned);
    let Id = || Invocation.Text("Id").map(str::to_owned);
    match Operation {
        JobOperation::Observe => {
            let View = Invocation
                .Client
                .Request(Command::Job(JobCommand::Observe {
                    Session: Session()?,
                    Id: Id()?,
                    After: Invocation.Number("After", 0)?,
                }))
                .await?;
            Valid("JobObservation", &View)?;
            Ok(Some(View))
        }
        JobOperation::Interact => {
            let Value = RequestFile(
                Invocation.Text("File")?,
                ArmillaryProtocol::LimitJobInteractionBytes,
                "Job interaction",
            )
            .await?;
            Valid("JobInteractionRequest", &Value)?;
            let Receipt = Invocation
                .Client
                .Request(Command::Job(JobCommand::Interact {
                    Session: Session()?,
                    Id: Id()?,
                    Request: Box::new(serde_json::from_value(Value).expect("Validated request")),
                }))
                .await?;
            Valid("JobInteractionReceipt", &Receipt)?;
            Ok(Some(Receipt))
        }
        JobOperation::WorkflowNodes => {
            let Nodes = Invocation
                .Client
                .Request(Command::Host(HostCommand::WorkflowNodes))
                .await?;
            Valid("WorkflowNodeList", &Nodes)?;
            Ok(Some(Nodes))
        }
        JobOperation::WorkflowSignal => Signal(Invocation).await.map(Some),
        JobOperation::WorkflowCheck => {
            let Request = RequestFile(
                Invocation.Text("File")?,
                ArmillaryProtocol::LimitRequestBytes,
                "Workflow draft check",
            )
            .await?;
            Valid("WorkflowCheckRequest", &Request)?;
            let Result = Invocation
                .Client
                .Request(Command::Host(HostCommand::CheckWorkflow(Box::new(
                    serde_json::from_value(Request).expect("Validated workflow check"),
                ))))
                .await?;
            Valid("WorkflowCheckResult", &Result)?;
            Ok(Some(Result))
        }
        JobOperation::WorkflowReconcile => ReconcileActivity(Invocation).await.map(Some),
        JobOperation::WorkflowActivity => Activity(Invocation).await,
        JobOperation::ArtifactExport => Export(Invocation).await,
        JobOperation::ArtifactImport => ImportAttachment(Invocation).await,
        JobOperation::MediaList => ListMedia(Invocation).await,
        JobOperation::List => {
            let Request = Command::Job(JobCommand::List {
                Session: Session()?,
                Before: Invocation
                    .Optional("Before")
                    .map(|_| Invocation.Number("Before", 0))
                    .transpose()?,
            });
            Present(Invocation, JobView::List, Request).await
        }
        JobOperation::Get => {
            let Request = Command::Job(JobCommand::Get {
                Session: Session()?,
                Id: Id()?,
            });
            Present(Invocation, JobView::Detail, Request).await
        }
        JobOperation::Notice => {
            let Session = Session()?;
            let Id = Id()?;
            let Receipt = Invocation
                .Client
                .Request(Command::Job(JobCommand::Notice {
                    Session: Session.clone(),
                    Id: Id.clone(),
                }))
                .await?;
            Valid("SessionInput", &Receipt)?;
            if Receipt["SessionId"].as_str() != Some(&Session)
                || Receipt["Source"]["Kind"] != "JobNotice"
                || Receipt["Source"]["TaskId"].as_str() != Some(&Id)
            {
                return Err(Failure::New(
                    "Protocol.Identity",
                    "Unexpected Job notification",
                ));
            }
            Ok(Some(Receipt))
        }
        JobOperation::Output => {
            let Request = Command::Job(JobCommand::Output {
                Session: Session()?,
                Id: Id()?,
                After: Invocation.Number("After", 0)?,
            });
            Present(Invocation, JobView::Output, Request).await
        }
        JobOperation::Cancel => {
            let Request = Command::Job(JobCommand::Cancel {
                Session: Session()?,
                Id: Id()?,
            });
            Present(Invocation, JobView::Detail, Request).await
        }
        JobOperation::WorkflowResume => {
            let Request = Command::Job(JobCommand::ResumeWorkflow {
                Session: Session()?,
                Id: Id()?,
            });
            Present(Invocation, JobView::Settled, Request).await
        }
        JobOperation::Reconcile => {
            let Request = Command::Job(JobCommand::Reconcile {
                Session: Session()?,
                Id: Id()?,
                Request: serde_json::from_value(
                    RequestFile(
                        Invocation.Text("File")?,
                        ArmillaryProtocol::LimitRequestBytes,
                        "Reconciliation request",
                    )
                    .await?,
                )
                .map_err(|Error| Failure::New("Argument.Json", Error.to_string()))?,
            });
            Present(Invocation, JobView::Detail, Request).await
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
async fn Signal(Invocation: &Invocation<'_>) -> Result<Value> {
    let Bytes = tokio::fs::read(Invocation.Text("File")?)
        .await
        .map_err(|Error| Failure::New("Argument.File", Error.to_string()))?;
    let Request = crate::Waits::Request(&Bytes)?;
    let Wait = Invocation
        .Client
        .Request(Command::Job(JobCommand::SignalWorkflow {
            Session: Invocation.Text("Session")?.into(),
            Id: Invocation.Text("Id")?.into(),
            Request: Box::new(Request.clone()),
        }))
        .await?;
    crate::Waits::ValidateResponse(&Wait, &Request)?;
    Ok(Wait)
}
async fn ReconcileActivity(Invocation: &Invocation<'_>) -> Result<Value> {
    let Request = RequestFile(Invocation.Text("File")?, 131072, "Investigation request").await?;
    ArmillaryProtocol::ValidateDocument("WorkflowReconcileRequest", &Request)
        .map_err(|Error| Failure::New("Argument.Json", Error))?;
    let Recorded = Invocation
        .Client
        .Request(Command::Job(JobCommand::ReconcileWorkflowActivity {
            Session: Invocation.Text("Session")?.into(),
            Id: Invocation.Text("Id")?.into(),
            Sequence: Invocation.Number("Sequence", 0)?,
            Request: Box::new(serde_json::from_value(Request).expect("Validated request")),
        }))
        .await?;
    Valid("WorkflowActivity", &Recorded)?;
    Ok(Recorded)
}
async fn Activity(Invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let Path = Invocation.Text("Path")?;
    let After = Invocation.Number("After", 0)?;
    let Page = Invocation
        .Client
        .Request(Command::Job(JobCommand::WorkflowActivity {
            Session: Invocation.Text("Session")?.into(),
            Id: Invocation.Text("Id")?.into(),
            Path: Path.into(),
            After,
        }))
        .await?;
    crate::Activity::Validate(&Page, Path, After)?;
    if Invocation.JsonMode {
        return Ok(Some(Page));
    }
    crate::Output::Line(crate::Activity::Render(&Page, Invocation.Locale)?);
    Ok(None)
}
async fn ListMedia(Invocation: &Invocation<'_>) -> Result<Option<Value>> {
    let Page = Invocation
        .Client
        .ListSessionMedia(Invocation.Text("Session")?, Invocation.Optional("Before"))
        .await?;
    if Invocation.JsonMode {
        return Ok(Some(json!(Page)));
    }
    let mut Table = crate::Present::Table::New([
        Invocation.Locale.T(M::ArtifactId),
        Invocation.Locale.T(M::MediaType),
        Invocation.Locale.T(M::FieldOutputBytes),
    ]);
    for Artifact in Page.Items {
        Table.Push(vec![
            vec![crate::Present::Plain(Artifact.Id)],
            vec![crate::Present::Plain(Artifact.MediaType)],
            vec![crate::Present::Plain(Artifact.Size)],
        ]);
    }
    let mut Output = crate::Present::Text::default();
    Output.Rows(Table.Rows(None));
    if let Some(Cursor) = Page.NextBefore {
        Output.Line(format!("--before {Cursor}"));
    }
    crate::Output::Show(&Output);
    Ok(None)
}
async fn ImportAttachment(Invocation: &Invocation<'_>) -> Result<Option<Value>> {
    use ArmillaryProtocol::LimitMediaAttachmentBytes;
    use tokio::io::AsyncReadExt;
    let Path = Invocation.Text("File")?;
    let Failed = |Error: std::io::Error| Failure::New("File.Read", Error.to_string());
    let Metadata = tokio::fs::metadata(Path).await.map_err(Failed)?;
    if !Metadata.is_file() {
        return Err(Failure::New(
            "File.Read",
            "Media attachment must be a regular file",
        ));
    }
    let OverLimit = || {
        Failure::New(
            "Attachment.Limit",
            "Media attachment exceeds its byte limit",
        )
    };
    if Metadata.len() > LimitMediaAttachmentBytes {
        return Err(OverLimit());
    }
    let mut Bytes = Vec::new();
    tokio::fs::File::open(Path)
        .await
        .map_err(Failed)?
        .take(LimitMediaAttachmentBytes + 1)
        .read_to_end(&mut Bytes)
        .await
        .map_err(Failed)?;
    if Bytes.len() as u64 > LimitMediaAttachmentBytes {
        return Err(OverLimit());
    }
    let Artifact = Invocation
        .Client
        .ImportSessionAttachment(Invocation.Text("Session")?, Bytes)
        .await?;
    if Invocation.JsonMode {
        return Ok(Some(json!(Artifact)));
    }
    crate::Output::Line(
        Invocation
            .Locale
            .T(M::ArtifactImported { Id: &Artifact.Id }),
    );
    Ok(None)
}

async fn Export(Invocation: &Invocation<'_>) -> Result<Option<Value>> {
    use std::io::Write;
    let Bytes = Invocation
        .Client
        .Artifact(Invocation.Text("Session")?, Invocation.Text("Id")?)
        .await?;
    let Path = Invocation.Text("File")?;
    let Failed = |Error: std::io::Error| Failure::New("File.Export", Error.to_string());
    let mut Options = std::fs::OpenOptions::new();
    Options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        Options.mode(0o600);
    }
    let mut File = Options.open(Path).map_err(Failed)?;
    File.write_all(&Bytes)
        .and_then(|_| File.sync_all())
        .map_err(Failed)?;
    if Invocation.JsonMode {
        return Ok(Some(json!({"Path":Path,"Bytes":Bytes.len()})));
    }
    crate::Output::Line(Invocation.Locale.T(M::ArtifactSaved { Path }));
    Ok(None)
}
async fn Present(
    Invocation: &Invocation<'_>,
    View: JobView,
    Request: Command,
) -> Result<Option<Value>> {
    let mut Response = Invocation.Client.Request(Request).await?;
    if View == JobView::Settled && Invocation.Client.IsLocal() {
        Response = SettleLocalWorkflow(Invocation, Response).await?;
    }
    if Invocation.JsonMode {
        return Ok(Some(Response));
    }
    let Locale = Invocation.Locale;
    let Text = match View {
        JobView::List => {
            Valid("JobList", &Response)?;
            crate::Output::Show(&crate::Views::Jobs(
                Locale,
                &Response,
                crate::Output::Columns(),
            )?);
            return Ok(None);
        }
        JobView::Output => crate::Effects::JobOutput(&Response, Locale)?,
        JobView::Detail | JobView::Settled => {
            Valid("JobView", &Response)?;
            crate::Effects::Job(&Response, Locale)?
        }
    };
    crate::Output::Line(&Text);
    if let Some(Cursor) = Response["NextCursor"].as_str() {
        crate::Output::Line(format_args!("{}: {Cursor}", Locale.T(M::JobOutputCursor)));
    }
    Ok(None)
}
/// An embedded Host lives for this command, so it stays alive until the
/// resumed workflow settles; Ctrl-C interrupts it at a checkpoint.
async fn SettleLocalWorkflow(Invocation: &Invocation<'_>, mut Job: Value) -> Result<Value> {
    while matches!(Job["Summary"]["State"].as_str(), Some("Queued" | "Running")) {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => break,
            _ = tokio::time::sleep(std::time::Duration::from_millis(100)) => {}
        }
        Job = Invocation
            .Client
            .Request(Command::Job(JobCommand::Get {
                Session: Invocation.Text("Session")?.into(),
                Id: Invocation.Text("Id")?.into(),
            }))
            .await?;
    }
    Ok(Job)
}
