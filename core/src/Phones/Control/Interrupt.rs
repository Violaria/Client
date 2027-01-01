//! Consume only local status signals, never copy challenge text to a tool.
//! The physical hold survives task cancellation, reconnects and process exit.
use super::*;
use std::io::Write;

pub(super) struct Guard<'a> {
    pub Channel: Channel::Session,
    pub CallId: &'a str,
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
            Some(Value) if Value.starts_with("Blocked.") => Err(Channel::Blocked(Value)),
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

    // IssueOnce holds the device lock and has already recorded the action.
    // Calibration may run only inside that exact dispatch.
    pub fn InFlight(&self) -> bool {
        !self.CallId.is_empty()
            && !crate::Interaction::Interrupted(self.Base)
            && std::fs::read_to_string(self.Base.with_extension("pending"))
                .is_ok_and(|Active| Active == self.CallId)
    }

    pub async fn Calibrate(
        &self,
        Transport: &str,
        Component: &str,
        Command: &Value,
    ) -> Outcome<Value> {
        if Command["Action"] != "Calibrate" || !self.InFlight() {
            return Err(Protected());
        }
        self.Read(Transport, Component, Command).await
    }

    pub async fn Read(&self, Transport: &str, Component: &str, Command: &Value) -> Outcome<Value> {
        self.Invoke(Transport, Component, Command)
            .await
            .map_err(|Error| {
                if Error.Unknown == Some(true) {
                    Protected()
                } else {
                    Error
                }
            })
    }

    /// The first of two identical page reads only places the crop. Searching the
    /// page for every prompt takes as long as the read itself, and the second
    /// read still does so before a frame leaves the node. A refusal is read again
    /// in full, so a verification page pauses the phone as before.
    pub async fn Place(&self, Transport: &str, Component: &str, Query: &Value) -> Outcome<Value> {
        let mut Plain = Query.clone();
        let Searches = Plain
            .as_object_mut()
            .and_then(|Fields| Fields.remove("Prompts"))
            .is_some();
        match self.Read(Transport, Component, &Plain).await {
            Err(Error) if Searches && Error.Code == "Phone.Protected" => {
                self.Read(Transport, Component, Query).await
            }
            Result => Result,
        }
    }

    pub async fn Invoke(
        &self,
        Transport: &str,
        Component: &str,
        Command: &Value,
    ) -> Outcome<Value> {
        let Reply = self.Channel.Invoke(Transport, Component, Command).await?;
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
            Channel: Default::default(),
            CallId: "",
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
            Channel: Default::default(),
            CallId: "",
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

    #[tokio::test]
    async fn CalibrationIsScopedToItsOwnDispatchedAction() {
        let Home = tempfile::tempdir().unwrap();
        let Base = Paths(Home.path(), "input");
        let Guard = Guard {
            Channel: Default::default(),
            Base: &Base,
            Registration: "reg",
            Policy: None,
            CallId: "current",
        };
        assert!(!Guard.InFlight());
        let Other = Pending::Begin(&Base, "other").unwrap();
        assert!(!Guard.InFlight());
        Other.Finish().unwrap();
        let Own = Pending::Begin(&Base, Guard.CallId).unwrap();
        assert!(Guard.InFlight());
        assert!(CheckStop(&Base).is_err());
        assert!(
            Guard
                .Read("", "", &json!({"Action":"Observe"}))
                .await
                .is_err()
        );
        assert!(
            Guard
                .Calibrate("", "", &json!({"Action":"Tap"}))
                .await
                .is_err()
        );
        for Marker in ["hold", "contact"] {
            let Path = Base.with_extension(Marker);
            std::fs::write(&Path, "busy").unwrap();
            assert!(!Guard.InFlight());
            assert!(
                Guard
                    .Calibrate("", "", &json!({"Action":"Calibrate"}))
                    .await
                    .is_err()
            );
            std::fs::remove_file(Path).unwrap();
        }
        Own.Finish().unwrap();
        assert!(!Guard.InFlight());
    }

    // The stub logs each request and answers by the prompts it carries.
    #[cfg(unix)]
    #[tokio::test]
    async fn PlacingACropSkipsPromptsUnlessThePageIsRefused() {
        use base64::{Engine, engine::general_purpose::STANDARD};
        use std::os::unix::fs::PermissionsExt;
        const Marker: &str = "ARMILLARY_TEST_PROMPT_SEARCH";
        const Name: &str =
            "Phones::Control::Interrupt::Tests::PlacingACropSkipsPromptsUnlessThePageIsRefused";
        if std::env::var_os(Marker).is_none() {
            let Home = tempfile::tempdir().unwrap();
            let Script = Home.path().join("adb");
            let Key = hex::encode("Prompts");
            std::fs::write(&Script, format!("#!/bin/sh\nhere=${{0%/*}}\ncase \"$*\" in\n*{Key}*) kind=full ;;\n*) kind=plain ;;\nesac\necho $kind >> $here/log\nread -r line < $here/$kind\necho \"INSTRUMENTATION_RESULT: Reply=$line\"\necho 'INSTRUMENTATION_CODE: -1'\n")).unwrap();
            std::fs::set_permissions(Script, std::fs::Permissions::from_mode(0o700)).unwrap();
            let Exit = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", Name])
                .env(Marker, "1")
                .env("PATH", Home.path())
                .output()
                .unwrap();
            assert!(
                Exit.status.success() && String::from_utf8_lossy(&Exit.stdout).contains("1 passed"),
                "{}",
                String::from_utf8_lossy(&Exit.stdout)
            );
            return;
        }
        let Home = PathBuf::from(std::env::var_os("PATH").unwrap());
        let Base = Paths(&Home, "device");
        let Guard = Guard {
            Channel: Default::default(),
            CallId: "",
            Base: &Base,
            Registration: "reg",
            Policy: None,
        };
        let Answer = |Kind: &str, Reply: Value| {
            std::fs::write(Home.join(Kind), STANDARD.encode(Reply.to_string()) + "\n").unwrap();
        };
        let Calls = || {
            let Log = std::fs::read_to_string(Home.join("log")).unwrap();
            std::fs::remove_file(Home.join("log")).unwrap();
            Log.lines().map(str::to_owned).collect::<Vec<_>>()
        };
        let Query = json!({"Action":"Observe","Prompts":{"Verification":["Verify"]}});
        Answer("plain", json!({"Revision":"a"}));
        Answer("full", json!("Verification"));
        let Placed = Guard.Place("1", "bridge", &Query).await.unwrap();
        assert_eq!(Placed["Revision"], "a");
        assert_eq!(Calls(), ["plain"]);
        assert!(CheckStop(&Base).is_ok());
        Answer("plain", json!("Blocked.Tree"));
        let Error = Guard.Place("1", "bridge", &Query).await.unwrap_err();
        assert_eq!(Error.Code, "Phone.Verification");
        assert_eq!(Calls(), ["plain", "full"]);
        assert!(CheckStop(&Base).is_err());
        let Plain = json!({"Action":"Observe"});
        assert!(Guard.Place("1", "bridge", &Plain).await.is_err());
        assert_eq!(Calls(), ["plain"]);
    }
}
