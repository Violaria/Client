//! What became of the changes this device was asked for. A change that is
//! asked for again is not made again.
use super::{DeviceFault, DeviceReply, Fault, Reply, ToolCall, ToolPreview};
use ArmillaryKernel::Attempts::{self, Attempt, ReceiptPort};
use serde_json::{Value, json};
use std::future::Future;
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
};

pub struct Ledger {
    Directory: PathBuf,
}
/// What the ledger knows of a call.
pub enum Entry {
    /// The call is new and is now recorded as begun.
    Begun,
    /// The call was answered this way, or began and has no known outcome.
    Known(Box<DeviceReply>),
}
impl Ledger {
    pub fn Open(State: &std::path::Path) -> io::Result<Self> {
        let Directory = State.join("folderCalls");
        crate::Platform::CreateDirectories(&Directory)?;
        // A delayed Host retry still names the original call, even after weeks offline.
        crate::Durable::SyncDirectory(State)?;
        Ok(Self { Directory })
    }
    fn Path(&self, Id: &str) -> PathBuf {
        self.Directory
            .join(format!("{}.json", super::Digest(Id.as_bytes())))
    }
    pub fn Begin(&self, Id: &str) -> io::Result<Entry> {
        let Path = self.Path(Id);
        match crate::Platform::PrivateFile().create_new(true).open(&Path) {
            Ok(mut File) => {
                File.write_all(b"{}")?;
                File.sync_all()?;
                crate::Durable::SyncDirectory(&self.Directory)?;
                Ok(Entry::Begun)
            }
            Err(Error) if Error.kind() == io::ErrorKind::AlreadyExists => {
                let Known = self.Recorded(Id)?.ok_or(io::ErrorKind::NotFound)?;
                Ok(Entry::Known(Box::new(Known)))
            }
            Err(Error) => Err(Error),
        }
    }
    pub(crate) fn Recorded(&self, Id: &str) -> io::Result<Option<DeviceReply>> {
        let Data = match fs::read(self.Path(Id)) {
            Ok(Data) => Data,
            Err(E) if E.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(E) => return Err(E),
        };
        // A process may have died after creating the claim but before writing it.
        let Record: Value = match serde_json::from_slice(&Data) {
            Ok(Record) => Record,
            Err(Error) if Error.is_eof() => Value::Null,
            Err(Error) => return Err(Error.into()),
        };
        let Known = match Record.get("Reply") {
            Some(Value) => serde_json::from_value(Value.clone())?,
            None => Reply(Err(Unknown(
                "The call began on this device and its outcome is not known",
            ))),
        };
        Ok(Some(Known))
    }
    /// Claim an absent ID before reporting that it never reached the device.
    /// A concurrent Invoke either won this claim or cannot execute it.
    pub(crate) fn Recall(&self, Id: &str) -> DeviceReply {
        let State = self.Begin(Id).and_then(|Entry| match Entry {
            Entry::Known(Answer) => Ok(Answer),
            Entry::Begun => {
                let Answer = Reply(Err(Fault(
                    "Workspace.Offline",
                    "This call did not reach the device",
                )));
                self.Finish(Id, &Answer)?;
                Ok(Box::new(Answer))
            }
        });
        match State {
            Ok(Answer) => *Answer,
            Err(Error) => Reply(Err(Unknown(Error.to_string()))),
        }
    }
    pub fn Finish(&self, Id: &str, Reply: &DeviceReply) -> io::Result<()> {
        crate::Project::Receipt::Replace(
            &self.Path(Id),
            &serde_json::to_vec(&json!({ "Reply": Reply }))?,
        )
    }
}

fn Unknown(Message: impl Into<String>) -> DeviceFault {
    let mut Error = Fault("Tool.EffectUnknown", Message);
    Error.Unknown = Some(true);
    Error
}

impl ReceiptPort<str> for Ledger {
    type Reply = Box<DeviceReply>;
    type Error = DeviceFault;

    async fn Begin(&self, Id: &str) -> Result<Attempt<Self::Reply, DeviceFault>, DeviceFault> {
        match self
            .Begin(Id)
            .map_err(|Error| Fault("File.State", Error.to_string()))?
        {
            Entry::Begun => Ok(Attempt::Registered),
            Entry::Known(mut Saved) => {
                if Saved
                    .Fault
                    .as_ref()
                    .is_some_and(|Error| Error.Unknown == Some(true))
                    && let Some(Error) = Saved.Fault.take()
                {
                    return Ok(Attempt::Unknown(Error));
                }
                Ok(Attempt::Completed(Saved))
            }
        }
    }

    async fn Record(&self, Id: &str, Result: &Self::Reply) -> Result<(), DeviceFault> {
        self.Finish(Id, Result)
            .map_err(|Error| Unknown(Error.to_string()))
    }
}

impl Ledger {
    /// The Host's device-call ID is the key of both historical and new claims.
    pub(crate) async fn Dispatch(
        &self,
        Id: &str,
        Call: &ToolCall,
        Preview: Option<&ToolPreview>,
        Driver: impl Future<Output = DeviceReply>,
    ) -> DeviceReply {
        let Outcome = Attempts::Dispatch(self, Id, async {
            if let Some(Preview) = Preview
                && let Err(Error) = ArmillaryKernel::ValidatePreview(Preview)
            {
                return Ok((Box::new(Reply(Err(Fault(&Error.Code, Error.Message)))), ()));
            }
            let mut Answer = Driver.await;
            if let Some(Result) = Answer.Result.take() {
                Answer.Result = Some(
                    ArmillaryKernel::ToolDispatch::ValidateResult(Call, Preview, Result)
                        .map_err(|Error| Unknown(Error.Message))?,
                );
            } else if Answer.Fault.is_none() {
                return Err(Unknown("The device returned no tool result"));
            }
            Ok((Box::new(Answer), ()))
        })
        .await;
        match Outcome {
            Ok(Completed) => *Completed.IntoReply(),
            Err(Error) => Reply(Err(Error)),
        }
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn RecallAndDeliveryContendForOneClaim() {
        let State = tempfile::tempdir().unwrap();
        let Reader = Ledger::Open(State.path()).unwrap();
        let Writer = Ledger::Open(State.path()).unwrap();
        let Start = std::sync::Barrier::new(2);
        std::thread::scope(|Threads| {
            let Recall = Threads.spawn(|| {
                Start.wait();
                Reader.Recall("racing")
            });
            Start.wait();
            let Claim = Writer.Begin("racing").unwrap();
            let Answer = Recall.join().unwrap().Fault.unwrap();
            match Claim {
                Entry::Begun => assert_eq!(Answer.Unknown, Some(true)),
                Entry::Known(_) => {
                    assert_eq!(Answer.Code, "Workspace.Offline");
                    assert_eq!(Writer.Recall("racing").Fault, Some(Answer));
                }
            }
        });
    }
    #[test]
    fn HistoricalClaimsSurviveAWeekOfflineAndTornClaimsStayUnknown() {
        let State = tempfile::tempdir().unwrap();
        let First = Ledger::Open(State.path()).unwrap();
        let Earlier = std::time::SystemTime::now() - std::time::Duration::from_secs(10 * 86400);
        let Answer = Reply(Err(Fault("File.Conflict", "Changed before writing")));
        for (Id, Body) in [
            ("Finished", json!({"Reply": Answer}).to_string()),
            ("Started", "{}".into()),
            ("Torn", "{".into()),
        ] {
            let FileName = First.Path(Id);
            fs::write(&FileName, Body).unwrap();
            fs::File::options()
                .write(true)
                .open(FileName)
                .unwrap()
                .set_modified(Earlier)
                .unwrap();
        }
        let Second = Ledger::Open(State.path()).unwrap();
        for Id in ["Started", "Torn", "Finished"] {
            let Entry::Known(Stored) = Second.Begin(Id).unwrap() else {
                panic!("Repeated {Id}");
            };
            if Id == "Finished" {
                assert_eq!(*Stored, Answer);
            } else {
                assert_eq!(Stored.Fault.unwrap().Unknown, Some(true));
            }
        }
        assert!(matches!(First.Begin("New").unwrap(), Entry::Begun));
        assert!(matches!(Second.Begin("New").unwrap(), Entry::Known(_)));
        First.Finish("New", &Answer).unwrap();
        assert!(matches!(Second.Begin("New").unwrap(), Entry::Known(Stored) if *Stored == Answer));
    }
}
