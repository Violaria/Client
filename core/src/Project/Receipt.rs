//! Record the local decision and effect against the remote model call ID.
use ArmillaryKernel::Attempts::{Attempt, ReceiptPort};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub(crate) use crate::Durable::ReplaceInDirectory as Replace;

pub(super) struct Receipt {
    Directory: PathBuf,
    Record: Value,
}

impl Receipt {
    pub(super) fn Prepare(
        Home: &Path,
        Scope: &str,
        ModelCall: &str,
        Tool: &ArmillaryProtocol::ToolCall,
        Project: &Path,
        Preview: &Value,
        Decision: super::Decision,
    ) -> io::Result<Self> {
        let Identity = serde_json::to_vec(&(Scope, ModelCall, &Tool.Id))?;
        let Id = format!("{:x}", Sha256::digest(Identity));
        let Ledger = Home.join("projectEffects");
        crate::Platform::CreateDirectories(&Ledger)?;
        let Directory = Ledger.join(Id);
        let Digest = format!("{:x}", Sha256::digest(serde_json::to_vec(Preview)?));
        let Record = json!({"ModelCall":ModelCall,"ToolCall":Tool.Id,"Tool":Tool.Name,
                            "Project":Project,"PreviewDigest":Digest,"Decision":Decision.Name(),
                            "Status":if Decision == super::Decision::Denied { "Denied" } else { "Started" }});
        Ok(Self { Directory, Record })
    }

    fn Denied() -> io::Error {
        io::Error::new(io::ErrorKind::PermissionDenied, "User approval not granted")
    }

    fn Previous(&self) -> io::Result<Attempt<io::Result<Value>, io::Error>> {
        let Unknown =
            || Attempt::Unknown(io::Error::other("Project effect has no confirmed result"));
        let Bytes = match fs::read(self.Directory.join("receipt.json")) {
            Ok(Bytes) => Bytes,
            Err(Error) if Error.kind() == io::ErrorKind::NotFound => return Ok(Unknown()),
            Err(Error) => return Err(Error),
        };
        let Old: Value = match serde_json::from_slice(&Bytes) {
            Ok(Old) => Old,
            Err(Error) if Error.is_eof() => return Ok(Unknown()),
            Err(Error) => return Err(Error.into()),
        };
        for Field in ["ModelCall", "ToolCall", "Tool", "Project", "PreviewDigest"] {
            if Old[Field] != self.Record[Field] {
                return Err(super::Invalid(
                    "Project call identity was reused with a different request",
                ));
            }
        }
        if self.Record["Decision"] == "Denied" || Old["Status"] == "Denied" {
            return Ok(Attempt::NotExecuted(Self::Denied()));
        }
        match Old["Status"].as_str() {
            Some("Completed") => {
                let Some(Result) = Old.get("Result") else {
                    // Earlier receipts kept the digest only. The effect must not be repeated.
                    return Ok(Attempt::Unknown(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        "Project effect completed before result storage was available",
                    )));
                };
                let Digest = ArmillaryKernel::HashBytes(&serde_json::to_vec(Result)?);
                if Old["ResultDigest"] != Digest {
                    return Ok(Unknown());
                }
                Ok(Attempt::Completed(Ok(Result.clone())))
            }
            Some("Failed") => {
                // Earlier failures only saved the status.
                let Message = match Old["Error"].as_str() {
                    Some(Message) => Message,
                    None => "Project effect failed",
                };
                Ok(Attempt::Completed(Err(io::Error::other(
                    Message.to_owned(),
                ))))
            }
            _ => Ok(Unknown()),
        }
    }
}

impl ReceiptPort<()> for Receipt {
    type Reply = io::Result<Value>;
    type Error = io::Error;

    async fn Begin(&self, _: &()) -> io::Result<Attempt<Self::Reply, Self::Error>> {
        // Exclusive directory creation claims the original (scope, model call, tool call).
        match fs::create_dir(&self.Directory) {
            Ok(()) => {}
            Err(Error) if Error.kind() == io::ErrorKind::AlreadyExists => return self.Previous(),
            Err(Error) => return Err(Error),
        }
        crate::Durable::SyncDirectory(self.Directory.parent().expect("ledger directory"))?;
        Replace(
            &self.Directory.join("receipt.json"),
            &serde_json::to_vec(&self.Record)?,
        )?;
        if self.Record["Decision"] == "Denied" {
            return Ok(Attempt::NotExecuted(Self::Denied()));
        }
        Ok(Attempt::Registered)
    }

    async fn Record(&self, _: &(), Outcome: &Self::Reply) -> io::Result<()> {
        let mut Record = self.Record.clone();
        match Outcome {
            Ok(Result) => {
                Record["Status"] = json!("Completed");
                Record["ResultDigest"] =
                    json!(ArmillaryKernel::HashBytes(&serde_json::to_vec(Result)?));
                Record["Result"] = Result.clone();
            }
            Err(Error) => {
                Record["Status"] = json!("Failed");
                Record["Error"] = json!(Error.to_string());
            }
        }
        Replace(
            &self.Directory.join("receipt.json"),
            &serde_json::to_vec(&Record)?,
        )
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    use crate::Project::Decision;
    use ArmillaryKernel::Attempts::Dispatch;

    #[tokio::test]
    async fn NewAndHistoricalReceiptsPreventDuplicateExecution() {
        let Root = tempfile::tempdir().unwrap();
        let Prepare = |Id: &str, Decision| {
            let Tool = ArmillaryProtocol::ToolCall {
                Id: Id.into(),
                Name: "Write".into(),
                Arguments: json!({}),
            };
            Receipt::Prepare(
                Root.path(),
                "mcp",
                Id,
                &Tool,
                Root.path(),
                &Tool.Arguments,
                Decision,
            )
            .unwrap()
        };
        let Original = Prepare("saved", Decision::Operator);
        let First = Dispatch(&Original, &(), async { Ok((Ok(json!({"Version":2})), ())) })
            .await
            .unwrap();
        assert_eq!(First.IntoReply().unwrap()["Version"], 2);
        async fn Never() -> io::Result<(io::Result<Value>, ())> {
            panic!("duplicate execution")
        }
        let Replay = Dispatch(&Prepare("saved", Decision::Operator), &(), Never())
            .await
            .unwrap();
        assert_eq!(Replay.IntoReply().unwrap()["Version"], 2);
        let Denied = Prepare("denied", Decision::Denied);
        assert!(Dispatch(&Denied, &(), Never()).await.is_err());
        assert!(
            Dispatch(&Prepare("denied", Decision::Operator), &(), Never())
                .await
                .is_err()
        );
        for Status in ["Completed", "Started"] {
            let Legacy = Prepare(Status, Decision::Operator);
            fs::create_dir(&Legacy.Directory).unwrap();
            let mut Record = Legacy.Record.clone();
            Record["Status"] = json!(Status);
            Record["ResultDigest"] = json!("old");
            let Body = serde_json::to_vec(&Record).unwrap();
            let Path = Legacy.Directory.join("receipt.json");
            fs::write(&Path, &Body).unwrap();
            assert!(Dispatch(&Legacy, &(), Never()).await.is_err());
            assert_eq!(fs::read(Path).unwrap(), Body);
        }
    }
}
