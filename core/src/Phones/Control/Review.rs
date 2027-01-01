//! An operator can resolve only the effect that still fences this physical
//! terminal. A crash after recording the receipt leaves a retryable cleanup.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub enum Decision {
    Applied,
    NotApplied,
}

fn PendingId(Base: &Path) -> Outcome<String> {
    std::fs::read_to_string(Base.with_extension("pending"))
        .ok()
        .filter(|Id| {
            Id.len() == 64
                && Id
                    .bytes()
                    .all(|B| B.is_ascii_hexdigit() && !B.is_ascii_uppercase())
        })
        .ok_or_else(Stale)
}

fn Local<T>(Name: &str, Work: impl FnOnce(&Path, &Path) -> Outcome<T>) -> Result<T> {
    let State = StateHome()?;
    let Result = WithProfile(&State, |Record| {
        let mut Matches = Record
            .Phones
            .iter()
            .filter(|B| B.Configuration.Name == Name);
        let Result = match (Matches.next(), Matches.next()) {
            (Some(B), None) => Work(&State, &Paths(&State, &B.Identity)),
            _ => Err(Deny()),
        };
        (Result, false)
    })?;
    Result.map_err(|Error| Failure::New(&Error.Code, Error.Message))
}

pub fn Review(Name: &str) -> Result<String> {
    Local(Name, |_, Base| {
        let _Idle = Lock(Base, "lock")?;
        PendingId(Base)
    })
}

pub fn Reconcile(Name: &str, Id: &str, Outcome: Decision) -> Result<()> {
    Local(Name, |State, Base| ResolvePending(State, Base, Id, Outcome))
}

fn ResolvePending(State: &Path, Base: &Path, Id: &str, Decision: Decision) -> Outcome<()> {
    let _Operator = Lock(Base, "operator")?;
    let _Idle = Lock(Base, "lock")?;
    if PendingId(Base)? != Id {
        return Err(Stale());
    }
    let Ledger = Ledger::Open(State).map_err(|_| Deny())?;
    let Prior = match Ledger.Recorded(Id).map_err(|_| Deny())? {
        Some(Prior) => Prior,
        None => {
            if Decision == Decision::Applied {
                return Err(Stale());
            }
            let Reply = Ledger.Recall(Id);
            if !Reply
                .Fault
                .as_ref()
                .is_some_and(|F| F.Code == "Workspace.Offline" && F.Unknown != Some(true))
            {
                return Err(Unknown());
            }
            Reply
        }
    };
    let Applied = Decision == Decision::Applied;
    if Prior.Fault.is_some() && Prior.Result.is_some() {
        return Err(Unknown());
    }
    if let Some(Fault) = Prior.Fault {
        if Fault.Unknown == Some(true) && Fault.Code == "Tool.EffectUnknown" {
            let Response = if Applied {
                let Call = ToolCall {
                    Id: Id.to_owned(),
                    Name: "Phone".into(),
                    Arguments: Value::Null,
                };
                Reply(Ok(Answer(&Call, json!({"Applied":true,"Verified":true}))))
            } else {
                Reply(Err(FolderWorkspace::Fault(
                    "Phone.NotApplied",
                    "Operator verified that the action did not take effect",
                )))
            };
            Ledger.Finish(Id, &Response).map_err(|_| Unknown())?;
        } else if Applied
            || Fault.Unknown == Some(true)
            || !matches!(
                Fault.Code.as_str(),
                "Phone.Stale"
                    | "Phone.Protected"
                    | "Phone.NotApplied"
                    | "Workspace.Offline"
                    | "Phone.Loading"
                    | "Phone.Verification"
                    | "Phone.Denied"
                    | "Phone.Busy"
            )
        {
            return Err(Stale());
        }
    } else if !Applied
        || !Prior.Result.is_some_and(|R| {
            R.CallId == Id
                && R.Name == "Phone"
                && !R.IsError
                && R.Content == json!({"Applied":true,"Verified":true})
        })
    {
        return Err(Stale());
    }
    crate::Durable::ReplaceFile(
        &Base.with_extension("epoch"),
        Uuid::new_v4().to_string().as_bytes(),
    )
    .map_err(|_| Deny())?;
    std::fs::remove_file(Base.with_extension("pending")).map_err(|_| Deny())?;
    crate::Durable::SyncDirectory(State).map_err(|_| Deny())
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn WrongIdAndBusyTerminalStayBlocked() {
        let Home = tempfile::tempdir().unwrap();
        let State = Home.path();
        let Base = Paths(State, "android");
        let Id = "a".repeat(64);
        Pending::Begin(&Base, &Id).unwrap();
        let Ledger = Ledger::Open(State).unwrap();
        Ledger.Begin(&Id).unwrap();
        assert!(ResolvePending(State, &Base, &"b".repeat(64), Decision::Applied).is_err());
        let _Busy = Lock(&Base, "lock").unwrap();
        assert!(ResolvePending(State, &Base, &Id, Decision::Applied).is_err());
        assert_eq!(PendingId(&Base).unwrap(), Id);
        assert_eq!(Ledger.Recall(&Id).Fault.unwrap().Unknown, Some(true));
    }
    #[test]
    fn OriginalReceiptSurvivesRestartAndRejectsConflictingCleanup() {
        for Action in [Decision::Applied, Decision::NotApplied] {
            let Home = tempfile::tempdir().unwrap();
            let State = Home.path();
            let Base = Paths(State, "android");
            let Id = "a".repeat(64);
            Ledger::Open(State).unwrap().Begin(&Id).unwrap();
            Pending::Begin(&Base, &Id).unwrap();
            let Before = Connection(&Base, "one").unwrap();
            ResolvePending(State, &Base, &Id, Action).unwrap();
            assert_ne!(Connection(&Base, "one").unwrap(), Before);
            assert!(CheckStop(&Base).is_ok());
            let Prior = Ledger::Open(State).unwrap().Recall(&Id);
            if Action == Decision::Applied {
                assert_eq!(Prior.Result.unwrap().CallId, Id);
            } else {
                assert_eq!(Prior.Fault.unwrap().Code, "Phone.NotApplied");
            }
            Pending::Begin(&Base, &Id).unwrap();
            let Other = if Action == Decision::Applied {
                Decision::NotApplied
            } else {
                Decision::Applied
            };
            assert!(ResolvePending(State, &Base, &Id, Other).is_err());
            assert!(CheckStop(&Base).is_err());
            ResolvePending(State, &Base, &Id, Action).unwrap();
        }
    }
    #[test]
    fn KnownRefusalsAllowOnlyMatchingCleanupAndKeepVerificationPaused() {
        for (Signal, Code) in [
            ("Loading", "Phone.Loading"),
            ("Verification", "Phone.Verification"),
            ("Protected", "Phone.Protected"),
        ] {
            let Home = tempfile::tempdir().unwrap();
            let State = Home.path();
            let Base = Paths(State, "fixture");
            let Id = "c".repeat(64);
            let Guard = Interrupt::Guard {
                Channel: Default::default(),
                CallId: "",
                Base: &Base,
                Registration: "fixture",
                Policy: None,
            };
            let Failure = if Signal == "Protected" {
                Protected()
            } else {
                Guard.Inspect(json!(Signal)).unwrap_err()
            };
            assert_eq!(Failure.Code, Code);
            let Ledger = Ledger::Open(State).unwrap();
            let Marker = Pending::Begin(&Base, &Id).unwrap();
            assert!(matches!(Ledger.Begin(&Id).unwrap(), Entry::Begun));
            Ledger.Finish(&Id, &Reply(Err(Failure))).unwrap();
            drop(Marker);
            drop(Ledger);
            assert_eq!(
                Ledger::Open(State).unwrap().Recall(&Id).Fault.unwrap().Code,
                Code
            );
            assert!(ResolvePending(State, &Base, &Id, Decision::Applied).is_err());
            assert_eq!(PendingId(&Base).unwrap(), Id);
            ResolvePending(State, &Base, &Id, Decision::NotApplied).unwrap();
            assert!(!Base.with_extension("pending").exists());
            assert_eq!(
                Base.with_extension("hold").exists(),
                Signal == "Verification"
            );
        }
    }
}
