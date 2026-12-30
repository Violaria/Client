//! Consume only local status signals, never copy challenge text to a tool.
//! The physical hold survives task cancellation, reconnects and process exit.
use super::*;
use std::io::Write;

pub(super) struct Guard<'a> {
    pub Base: &'a Path,
    pub Registration: &'a str,
    pub Policy: Option<&'a Controls::Controls>,
}

pub(super) fn Loading() -> DeviceFault {
    Fault("Phone.Loading", "Wait for a fresh phone observation")
}

pub(super) fn Verification() -> DeviceFault {
    Fault("Phone.Verification", "Verification requires human control")
}

impl Guard<'_> {
    fn Pause(&self) -> Outcome<()> {
        // Do not replace a concurrent human takeover or an existing pause.
        let Path = self.Base.with_extension("hold");
        let mut File = match crate::Platform::PrivateFile()
            .create_new(true)
            .write(true)
            .open(&Path)
        {
            Ok(File) => File,
            Err(E) if E.kind() == std::io::ErrorKind::AlreadyExists => return Ok(()),
            Err(_) => return Err(Unknown()),
        };
        let Marker = format!("{}:Pause:{}", self.Registration, Uuid::new_v4());
        File.write_all(Marker.as_bytes())
            .and_then(|()| File.sync_all())
            .map_err(|_| Unknown())?;
        crate::Durable::SyncDirectory(Path.parent().ok_or_else(Unknown)?).map_err(|_| Unknown())
    }

    pub fn Prepare(&self, Command: &mut Value) {
        if let Some(Policy) = self.Policy {
            Policy.Prompts(Command);
        }
    }

    pub fn Inspect(&self, Reply: Value) -> Outcome<Value> {
        match Reply.as_str() {
            Some("Verification") => {
                self.Pause()?;
                Err(Verification())
            }
            Some("VerificationAfter") => {
                self.Pause()?;
                // Only returned for an already verified UI action.
                Ok(json!("Done"))
            }
            Some("VerificationUnknown") => {
                self.Pause()?;
                Err(Unknown())
            }
            Some("Loading") => Err(Loading()),
            _ => Ok(Reply),
        }
    }

    pub async fn Read(&self, Transport: &str, Component: &str, Command: &Value) -> Outcome<Value> {
        CheckStop(self.Base)?;
        let Reply = InvokeBridge(Transport, Component, Command)
            .await
            .map_err(|_| Protected())?;
        self.Inspect(Reply)
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[tokio::test]
    async fn ChallengeBlocksNewWorkAndReturnInvalidatesOldConnection() {
        let Home = tempfile::tempdir().unwrap();
        let Base = Paths(Home.path(), "device");
        let Before = Connection(&Base, "usb").unwrap();
        let Guard = Guard {
            Base: &Base,
            Registration: "reg",
            Policy: None,
        };
        assert_eq!(
            Guard.Inspect(json!("Loading")).unwrap_err().Code,
            "Phone.Loading"
        );
        assert!(CheckStop(&Base).is_ok());
        assert_eq!(
            Guard.Inspect(json!("Verification")).unwrap_err().Code,
            "Phone.Verification"
        );
        assert_eq!(Status(&Base), PhoneState::Human);
        assert!(Permit::Acquire(&Base, LeaseTime).is_err());
        let Marker = std::fs::read_to_string(Base.with_extension("hold")).unwrap();
        assert!(Marker.starts_with("reg:Pause:"));
        assert_eq!(Guard.Inspect(json!("VerificationAfter")).unwrap(), "Done");
        assert_eq!(
            std::fs::read_to_string(Base.with_extension("hold")).unwrap(),
            Marker
        );
        Change(&Base, Handoff::Return).await.unwrap();
        assert_ne!(Before, Connection(&Base, "usb").unwrap());
        assert!(CheckStop(&Base).is_ok());
    }
    #[tokio::test]
    async fn UncertainInputRetainsReviewAndCannotOverwriteOperator() {
        let Home = tempfile::tempdir().unwrap();
        let Base = Paths(Home.path(), "device");
        let Guard = Guard {
            Base: &Base,
            Registration: "reg",
            Policy: None,
        };
        let Pending = Pending::Begin(&Base, "action").unwrap();
        std::fs::write(Base.with_extension("hold"), "operator").unwrap();
        assert_eq!(
            Guard
                .Inspect(json!("VerificationUnknown"))
                .unwrap_err()
                .Unknown,
            Some(true)
        );
        assert!(Change(&Base, Handoff::Return).await.is_err());
        assert_eq!(
            std::fs::read_to_string(Base.with_extension("hold")).unwrap(),
            "operator"
        );
        assert_eq!(
            std::fs::read_to_string(Base.with_extension("pending")).unwrap(),
            "action"
        );
        Pending.Finish().unwrap();
    }
}
