use super::*;
use crate::App::Submission::{DurableSubmission, SubmissionRequest};
use serde::{Deserialize, Serialize};
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Collection {
    pub EvidenceArtifactId: String,
    pub Archive: ArmillaryProtocol::VersionRef,
}
impl SubmissionRequest for Collection {
    const Schema: &'static str = "ResearchCollectRequest";
    const Receipt: &'static str = "ResearchCollectReceipt";
    fn Command(&self, Session: String, Key: String) -> Command {
        Command::Host(HostCommand::CollectResearchPage(
            ArmillaryProtocol::ResearchCollectRequest {
                OperationId: Key,
                SessionId: Session,
                EvidenceArtifactId: self.EvidenceArtifactId.clone(),
                Archive: self.Archive.clone(),
            },
        ))
    }
    fn ValidateRequest(&self) -> Result<()> {
        Checked(
            Self::Schema,
            &json!({"OperationId":"validation","SessionId":"validation","EvidenceArtifactId":self.EvidenceArtifactId,"Archive":self.Archive}),
        )
    }
    fn CustomReceipt(&self, Value: &Value, Session: &str) -> Result<bool> {
        Checked(Self::Receipt, Value)?;
        if Value["SessionId"] != Session || Value["EvidenceArtifactId"] != self.EvidenceArtifactId {
            return Err(Failure::New(
                "Research.ReceiptMismatch",
                "Collection returned another source",
            ));
        }
        Ok(true)
    }
}
pub(super) fn PendingCollection(Scope: &str, Directory: &Path, Session: &str) -> Result<Value> {
    serde_json::to_value(
        DurableSubmission::<Collection>::Open(&Directory.join("collections"), Scope, Session)?
            .Pending()?,
    )
    .map_err(|Error| Failure::New("Submission.Storage", Error.to_string()))
}
pub(super) async fn Collect(
    Client: &ClientPort,
    Scope: &str,
    Directory: &Path,
    Session: &str,
    Input: Option<Collection>,
) -> Result<View> {
    crate::Transport::Segment(Session)?;
    let Store =
        DurableSubmission::<Collection>::Open(&Directory.join("collections"), Scope, Session)?;
    let Pending = match Input {
        Some(Input) => Store.Prepare(Input, None)?,
        None => Store
            .Pending()?
            .ok_or_else(|| Failure::New("Submission.Empty", "No pending page collection"))?,
    };
    Ok(View {
        Kind: ViewKind::Collection,
        Value: Store.Submit(Client, &Pending).await?,
    })
}
/// Submits a collection request read from a file of at most 64 KiB.
pub(super) async fn CollectRequest(Client: &ClientPort, File: &str) -> Result<Value> {
    let Bytes = tokio::fs::read(File)
        .await
        .map_err(|Error| Failure::New("Argument.File", Error.to_string()))?;
    if Bytes.len() > 65536 {
        return Err(Failure::New(
            "Argument.File",
            "Collection request exceeds 64 KiB",
        ));
    }
    let Request: Value = serde_json::from_slice(&Bytes)
        .map_err(|Error| Failure::New("Argument.Json", Error.to_string()))?;
    ArmillaryProtocol::ValidateDocument("ResearchCollectRequest", &Request)
        .map_err(|Error| Failure::New("Argument.Json", Error))?;
    let Input = serde_json::from_value(Request)
        .map_err(|Error| Failure::New("Argument.Json", Error.to_string()))?;
    Client
        .Request(Command::Host(HostCommand::CollectResearchPage(Input)))
        .await
}
