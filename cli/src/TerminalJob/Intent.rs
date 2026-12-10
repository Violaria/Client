use super::*;
use crate::{
    App::Submission::{DurableSubmission, SubmissionRequest, stateDirectory},
    Ports::{ClientPort, Command, JobCommand},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mutation {
    pub identity: PtyIdentity,
    pub request: JobInteractionRequest,
}
impl SubmissionRequest for Mutation {
    const SCHEMA: &'static str = "JobInteractionRequest";
    const RECEIPT: &'static str = "JobInteractionReceipt";
    const RETAIN_REJECTED: bool = true;
    const MAX_PENDING_BYTES: u64 = ArmillaryProtocol::LimitRequestBytes;
    fn decodeRequest(value: Value) -> Result<Self> {
        ValidateDocument("PtyIdentity", &value["identity"]).map_err(|error| invalid(&error))?;
        ValidateDocument("JobInteractionRequest", &value["request"]).map_err(|error| invalid(&error))?;
        ValidateDocument("TerminalInteraction", &value["request"]["operation"])
            .map_err(|error| invalid(&error))?;
        let request: Self =
            serde_json::from_value(value).map_err(|error| invalid(&error.to_string()))?;
        request.validateRequest()?;
        Ok(request)
    }
    fn validateRequest(&self) -> Result<()> {
        ValidateDocument("PtyIdentity", &json!(self.identity)).map_err(|error| invalid(&error))?;
        ValidateDocument(Self::SCHEMA, &json!(self.request)).map_err(|error| invalid(&error))?;
        ValidateDocument("TerminalInteraction", &self.request.operation)
            .map_err(|error| invalid(&error))?;
        if self
            .request
            .sequence
            .parse::<u64>()
            .ok()
            .filter(|value| *value > 0 && *value <= LimitJobInteractions)
            .is_none()
        {
            return Err(identity());
        }
        if self.request.operation["kind"] == "input" {
            let data = self.request.operation["data"]
                .as_str()
                .ok_or_else(identity)?;
            let bytes = STANDARD.decode(data).map_err(|_| identity())?;
            if inputBytes(&bytes)? != self.request.operation {
                return Err(identity());
            }
        }
        Ok(())
    }
    fn command(&self, session: String, _key: String) -> Command {
        Command::Job(JobCommand::Interact {
            session,
            id: self.identity.jobId.clone(),
            request: Box::new(self.request.clone()),
        })
    }
    fn customReceipt(&self, value: &Value, session: &str) -> Result<bool> {
        ValidateDocument(Self::RECEIPT, value).map_err(|error| invalid(&error))?;
        let preview = &value["preview"];
        let plan = &preview["jobInteraction"];
        let mut canonical = plan.clone();
        canonical.sort_all_objects();
        let digest = format!(
            "{:x}",
            Sha256::digest(
                serde_json::to_vec(&canonical).map_err(|error| invalid(&error.to_string()))?
            )
        );
        let (ack, _) = view(&value["value"])?;
        sameIdentity(&self.identity, &ack.identity)?;
        if self.identity.sessionId != session
            || preview["kind"] != "jobInteraction"
            || preview["digest"] != digest
            || plan["jobId"] != self.identity.jobId
            || plan["request"] != json!(self.request)
            || ack.appliedSequence != self.request.sequence
            || (self.request.operation["kind"] == "resize"
                && json!(ack.size) != self.request.operation["size"])
        {
            return Err(identity());
        }
        Ok(true)
    }
}
pub type Journal = DurableSubmission<Mutation>;
pub fn open(scope: &str, session: &str, job: &str) -> Result<Journal> {
    let scope =
        serde_json::to_string(&(scope, job)).map_err(|error| invalid(&error.to_string()))?;
    Journal::open(&stateDirectory()?.join("terminalJobs"), &scope, session)
}
pub async fn deliver(
    client: ClientPort,
    scope: String,
    session: String,
    job: String,
    next: Option<Mutation>,
) -> Result<Value> {
    let (journal, pending) = tokio::task::spawn_blocking(move || {
        let journal = open(&scope, &session, &job)?;
        let pending = if let Some(next) = next {
            if next.identity.sessionId != session || next.identity.jobId != job {
                return Err(identity());
            }
            // New actions never stand in for an explicit retry, even if their bytes match.
            if journal.pending()?.is_some() {
                return Err(Failure::new(
                    "submission.pending",
                    "Retry the original terminal operation",
                ));
            }
            journal.prepare(next, None)?
        } else {
            journal
                .pending()?
                .ok_or_else(|| Failure::new("submission.empty", "No pending terminal operation"))?
        };
        if pending.request.identity.sessionId != session || pending.request.identity.jobId != job {
            return Err(identity());
        }
        Ok::<_, Failure>((journal, pending))
    })
    .await
    .map_err(|error| Failure::new("submission.storage", error.to_string()))??;
    journal.submitOwned(&client, pending).await
}
