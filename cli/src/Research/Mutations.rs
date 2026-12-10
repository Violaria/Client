use super::*;
use crate::App::Submission::{DurableSubmission, SubmissionRequest};
use serde::{Deserialize, Serialize};
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Collection {
    pub evidenceArtifactId: String,
    pub archive: ArmillaryProtocol::VersionRef,
}
impl SubmissionRequest for Collection {
    const SCHEMA: &'static str = "ResearchCollectRequest";
    const RECEIPT: &'static str = "ResearchCollectReceipt";
    fn command(&self, session: String, key: String) -> Command {
        Command::Host(HostCommand::CollectResearchPage(
            ArmillaryProtocol::ResearchCollectRequest {
                operationId: key,
                sessionId: session,
                evidenceArtifactId: self.evidenceArtifactId.clone(),
                archive: self.archive.clone(),
            },
        ))
    }
    fn validateRequest(&self) -> Result<()> {
        checked(
            Self::SCHEMA,
            &json!({"operationId":"validation","sessionId":"validation","evidenceArtifactId":self.evidenceArtifactId,"archive":self.archive}),
        )
    }
    fn customReceipt(&self, value: &Value, session: &str) -> Result<bool> {
        checked(Self::RECEIPT, value)?;
        if value["sessionId"] != session || value["evidenceArtifactId"] != self.evidenceArtifactId {
            return Err(Failure::new(
                "research.receiptMismatch",
                "Collection returned another source",
            ));
        }
        Ok(true)
    }
}
pub(super) fn pendingCollection(scope: &str, directory: &Path, session: &str) -> Result<Value> {
    serde_json::to_value(
        DurableSubmission::<Collection>::open(&directory.join("collections"), scope, session)?
            .pending()?,
    )
    .map_err(|error| Failure::new("submission.storage", error.to_string()))
}
pub(super) async fn collect(
    client: &ClientPort,
    scope: &str,
    directory: &Path,
    session: &str,
    input: Option<Collection>,
) -> Result<View> {
    crate::Transport::segment(session)?;
    let store =
        DurableSubmission::<Collection>::open(&directory.join("collections"), scope, session)?;
    let pending = match input {
        Some(input) => store.prepare(input, None)?,
        None => store
            .pending()?
            .ok_or_else(|| Failure::new("submission.empty", "No pending page collection"))?,
    };
    Ok(View {
        kind: ViewKind::Collection,
        value: store.submit(client, &pending).await?,
    })
}
/// Submits a collection request read from a file of at most 64 KiB.
pub(super) async fn collectRequest(client: &ClientPort, file: &str) -> Result<Value> {
    let bytes = tokio::fs::read(file)
        .await
        .map_err(|error| Failure::new("argument.file", error.to_string()))?;
    if bytes.len() > 65536 {
        return Err(Failure::new(
            "argument.file",
            "Collection request exceeds 64 KiB",
        ));
    }
    let request: Value = serde_json::from_slice(&bytes)
        .map_err(|error| Failure::new("argument.json", error.to_string()))?;
    ArmillaryProtocol::ValidateDocument("ResearchCollectRequest", &request)
        .map_err(|error| Failure::new("argument.json", error))?;
    let input = serde_json::from_value(request)
        .map_err(|error| Failure::new("argument.json", error.to_string()))?;
    client
        .request(Command::Host(HostCommand::CollectResearchPage(input)))
        .await
}
