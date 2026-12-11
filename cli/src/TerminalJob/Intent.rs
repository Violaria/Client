use super::*;
use crate::{
    App::Submission::{DurableSubmission, StateDirectory, SubmissionRequest},
    Ports::{ClientPort, Command, JobCommand},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mutation {
    pub Identity: PtyIdentity,
    pub Request: JobInteractionRequest,
}
impl SubmissionRequest for Mutation {
    const Schema: &'static str = "JobInteractionRequest";
    const Receipt: &'static str = "JobInteractionReceipt";
    const RetainRejected: bool = true;
    const MaxPendingBytes: u64 = ArmillaryProtocol::LimitRequestBytes;
    fn DecodeRequest(Value: Value) -> Result<Self> {
        ValidateDocument("PtyIdentity", &Value["Identity"]).map_err(|Error| Invalid(&Error))?;
        ValidateDocument("JobInteractionRequest", &Value["Request"])
            .map_err(|Error| Invalid(&Error))?;
        ValidateDocument("TerminalInteraction", &Value["Request"]["Operation"])
            .map_err(|Error| Invalid(&Error))?;
        let Request: Self =
            serde_json::from_value(Value).map_err(|Error| Invalid(&Error.to_string()))?;
        Request.ValidateRequest()?;
        Ok(Request)
    }
    fn ValidateRequest(&self) -> Result<()> {
        ValidateDocument("PtyIdentity", &json!(self.Identity)).map_err(|Error| Invalid(&Error))?;
        ValidateDocument(Self::Schema, &json!(self.Request)).map_err(|Error| Invalid(&Error))?;
        ValidateDocument("TerminalInteraction", &self.Request.Operation)
            .map_err(|Error| Invalid(&Error))?;
        if self
            .Request
            .Sequence
            .parse::<u64>()
            .ok()
            .filter(|Value| *Value > 0 && *Value <= LimitJobInteractions)
            .is_none()
        {
            return Err(Identity());
        }
        if self.Request.Operation["Kind"] == "Input" {
            let Data = self.Request.Operation["Data"]
                .as_str()
                .ok_or_else(Identity)?;
            let Bytes = STANDARD.decode(Data).map_err(|_| Identity())?;
            if InputBytes(&Bytes)? != self.Request.Operation {
                return Err(Identity());
            }
        }
        Ok(())
    }
    fn Command(&self, Session: String, _Key: String) -> Command {
        Command::Job(JobCommand::Interact {
            Session,
            Id: self.Identity.JobId.clone(),
            Request: Box::new(self.Request.clone()),
        })
    }
    fn CustomReceipt(&self, Value: &Value, Session: &str) -> Result<bool> {
        ValidateDocument(Self::Receipt, Value).map_err(|Error| Invalid(&Error))?;
        let Preview = &Value["Preview"];
        let Plan = &Preview["JobInteraction"];
        let mut Canonical = Plan.clone();
        Canonical.sort_all_objects();
        let Digest = format!(
            "{:x}",
            Sha256::digest(
                serde_json::to_vec(&Canonical).map_err(|Error| Invalid(&Error.to_string()))?
            )
        );
        let (Ack, _) = View(&Value["Value"])?;
        SameIdentity(&self.Identity, &Ack.Identity)?;
        if self.Identity.SessionId != Session
            || Preview["Kind"] != "JobInteraction"
            || Preview["Digest"] != Digest
            || Plan["JobId"] != self.Identity.JobId
            || Plan["Request"] != json!(self.Request)
            || Ack.AppliedSequence != self.Request.Sequence
            || (self.Request.Operation["Kind"] == "Resize"
                && json!(Ack.Size) != self.Request.Operation["Size"])
        {
            return Err(Identity());
        }
        Ok(true)
    }
}
pub type Journal = DurableSubmission<Mutation>;
pub fn Open(Scope: &str, Session: &str, Job: &str) -> Result<Journal> {
    let Scope =
        serde_json::to_string(&(Scope, Job)).map_err(|Error| Invalid(&Error.to_string()))?;
    Journal::Open(&StateDirectory()?.join("terminalJobs"), &Scope, Session)
}
pub async fn Deliver(
    Client: ClientPort,
    Scope: String,
    Session: String,
    Job: String,
    Next: Option<Mutation>,
) -> Result<Value> {
    let (Journal, Pending) = tokio::task::spawn_blocking(move || {
        let Journal = Open(&Scope, &Session, &Job)?;
        let Pending = if let Some(Next) = Next {
            if Next.Identity.SessionId != Session || Next.Identity.JobId != Job {
                return Err(Identity());
            }
            // New actions never stand in for an explicit retry, even if their bytes match.
            if Journal.Pending()?.is_some() {
                return Err(Failure::New(
                    "Submission.Pending",
                    "Retry the original terminal operation",
                ));
            }
            Journal.Prepare(Next, None)?
        } else {
            Journal
                .Pending()?
                .ok_or_else(|| Failure::New("Submission.Empty", "No pending terminal operation"))?
        };
        if Pending.Request.Identity.SessionId != Session || Pending.Request.Identity.JobId != Job {
            return Err(Identity());
        }
        Ok::<_, Failure>((Journal, Pending))
    })
    .await
    .map_err(|Error| Failure::New("Submission.Storage", Error.to_string()))??;
    Journal.SubmitOwned(&Client, Pending).await
}
