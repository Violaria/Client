use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

const Legacy: &str = r#"{"Registration":"12345678-1234-4123-8123-1234567890ab","Identity":"fixture","Configuration":{"Device":"lab","Name":"Lab","Target":"emulator-1","Isolated":true,"Kind":"Emulator","Applications":[{"Package":"org.armillary.fixture","Actions":["Observe","Tap"]}]}}"#;

#[test]
fn LegacyEnrollmentIsByteStableAndExplicitSelectionRenewsTrust() {
    let Original: Binding = serde_json::from_str(Legacy).unwrap();
    Original.Check().unwrap();
    assert_eq!(serde_json::to_string(&Original).unwrap(), Legacy);
    assert_eq!(
        Original.Trust(),
        "4b891531d9319f38edbc721c21f1900beffbe7425dde5b7a5cb07f9f7617e618"
    );
    let mut Data = json!(Original);
    for Invalid in [
        json!(null),
        json!("Legacy"),
        json!(""),
        json!("Test"),
        json!("HID"),
        json!("/path"),
    ] {
        Data["Configuration"]["InputDriver"] = Invalid;
        assert!(serde_json::from_value::<Binding>(Data.clone()).is_err());
    }
    Data["Configuration"]["InputDriver"] = json!("Android");
    let Explicit: Binding = serde_json::from_value(Data).unwrap();
    Explicit.Check().unwrap();
    assert_ne!(Explicit.Trust(), Original.Trust());
    let Connections = Connections::default();
    let Connect = |Binding: &Binding| {
        let Report = Binding.Report(PhoneState::Connected, None);
        assert!(json!(Report).get("InputDriver").is_none());
        Connections.Refresh(vec![(Report, Some("usb".into()))])[0]
            .ConnectionId
            .clone()
            .unwrap()
    };
    let First = Connect(&Original);
    assert_eq!(First, Connect(&Original));
    let Next = Connect(&Explicit);
    assert_ne!(First, Next);
    assert_ne!(Next, Connect(&Original));
}

struct Recording {
    Count: AtomicUsize,
    Response: &'static str,
}

impl Driver for Recording {
    fn Supports(&self, Kind: Kind) -> bool {
        Kind == Kind::Activate
    }

    fn Prepare<'a>(&'a self, Endpoint: Endpoint<'a>, Input: Intent<'a>) -> Outcome<Issue<'a>> {
        assert!(matches!(Input.Target, Target::Control(Some(0))));
        Ok(Box::pin(async move {
            self.Count.fetch_add(1, Ordering::SeqCst);
            if self.Response == "Disconnect" {
                std::future::pending::<()>().await;
            }
            Delivery::FromBridge(Endpoint.Guard.Inspect(json!(self.Response)))
        }))
    }
}

fn Button() -> (PhoneOperation, Page) {
    let mut View = Observation::New("revision".into());
    let Reference = View.Bind(0, true);
    let Operation = serde_json::from_value(json!({"Action":"Tap","PhoneId":"one","Package":Lab,
        "ConnectionId":"link","Generation":1,"Reference":Reference,"ObservationId":View.Id}))
    .unwrap();
    (
        Operation,
        Page {
            Package: Lab.into(),
            Visual: None,
            Business: None,
            Viewed: false,
            View,
        },
    )
}

fn Endpoint<'a>(Guard: &'a Interrupt::Guard<'a>) -> Endpoint<'a> {
    Endpoint {
        Transport: "local",
        Component: TestBridge,
        Guard,
    }
}

fn Call() -> ToolCall {
    ToolCall {
        Id: "c".repeat(64),
        Name: "Phone".into(),
        Arguments: Value::Null,
    }
}

#[test]
fn OnlyOrdinaryActionsReachTheDriver() {
    let (mut Op, mut Page) = Button();
    for Action in [
        PhoneAction::Observe,
        PhoneAction::Screenshot,
        PhoneAction::Launch,
        PhoneAction::OpenChat,
        PhoneAction::SendMessage,
        PhoneAction::Checkout,
        PhoneAction::Bill,
    ] {
        Op.Action = Action;
        assert_eq!(Kind::For(&Op, Some(&Page)), None);
    }
    for (Action, Control, Visual) in [
        (PhoneAction::Tap, Kind::Activate, Kind::Touch),
        (PhoneAction::Swipe, Kind::Scroll, Kind::Drag),
        (PhoneAction::Key, Kind::PageBack, Kind::SystemBack),
        (PhoneAction::Input, Kind::PresetText, Kind::EditText),
    ] {
        Op.Action = Action;
        Page.Visual = None;
        assert_eq!(Kind::For(&Op, Some(&Page)), Some(Control));
        Page.Visual = Some(json!({}));
        assert_eq!(Kind::For(&Op, Some(&Page)), Some(Visual));
    }
}

#[tokio::test]
async fn StaleTargetsAndLateRevocationNeverIssue() {
    let Home = tempfile::tempdir().unwrap();
    let Base = Paths(Home.path(), "fixture");
    let Ledger = Ledger::Open(Home.path()).unwrap();
    let Guard = Interrupt::Guard {
        Base: &Base,
        Registration: "local",
        Policy: None,
    };
    let Driver = Recording {
        Count: AtomicUsize::new(0),
        Response: "Done",
    };
    let (mut Op, Page) = Button();
    Op.Action = PhoneAction::Swipe;
    assert!(Prepare(&Driver, Endpoint(&Guard), Kind::Scroll, &Op, Some(&Page)).is_err());
    Op.Action = PhoneAction::Tap;
    let Work = Prepare(&Driver, Endpoint(&Guard), Kind::Activate, &Op, Some(&Page)).unwrap();
    let Result = IssueOnce(&Base, &Ledger, &Call(), || Err(Stale()), Work)
        .await
        .unwrap();
    assert_eq!(Result.Fault.unwrap().Code, "Phone.Stale");
    Op.Reference = Some("changed".into());
    for Candidate in [&Driver as &dyn Driver, Selection::Android.Driver()] {
        assert!(
            Prepare(
                Candidate,
                Endpoint(&Guard),
                Kind::Activate,
                &Op,
                Some(&Page)
            )
            .is_err()
        );
    }
    assert_eq!(Driver.Count.load(Ordering::SeqCst), 0);
    assert!(CheckStop(&Base).is_ok());
}

#[tokio::test]
async fn HandoffBetweenClaimAndIssueBlocksBothImplementations() {
    for Explicit in [false, true] {
        let Home = tempfile::tempdir().unwrap();
        let Base = Paths(Home.path(), "fixture");
        let Ledger = Ledger::Open(Home.path()).unwrap();
        let Guard = Interrupt::Guard {
            Base: &Base,
            Registration: "local",
            Policy: None,
        };
        let Recording = Recording {
            Count: AtomicUsize::new(0),
            Response: "Done",
        };
        let Candidate: &dyn Driver = if Explicit {
            Selection::Android.Driver()
        } else {
            &Recording
        };
        let (Op, Page) = Button();
        let Work = Prepare(
            Candidate,
            Endpoint(&Guard),
            Kind::Activate,
            &Op,
            Some(&Page),
        )
        .unwrap();
        let Result = IssueOnce(
            &Base,
            &Ledger,
            &Call(),
            || {
                std::fs::write(Base.with_extension("hold"), "Pause").unwrap();
                Ok(())
            },
            Work,
        )
        .await
        .unwrap();
        assert_eq!(Result.Fault.unwrap().Code, "Phone.Protected");
        assert!(Base.with_extension("hold").exists());
        assert_eq!(Recording.Count.load(Ordering::SeqCst), 0);
    }
}

#[tokio::test]
async fn VerifiedEffectIsRecordedOnceAndUnknownSurvivesRestart() {
    for Response in [
        "Done",
        "VerificationAfter",
        "VerificationUnknown",
        "Acknowledged",
        "Disconnect",
    ] {
        let Home = tempfile::tempdir().unwrap();
        let Base = Paths(Home.path(), "fixture");
        let Ledger = Ledger::Open(Home.path()).unwrap();
        let Guard = Interrupt::Guard {
            Base: &Base,
            Registration: "local",
            Policy: None,
        };
        let Driver = Recording {
            Count: AtomicUsize::new(0),
            Response,
        };
        let (Op, Page) = Button();
        let Call = Call();
        let Work = || Prepare(&Driver, Endpoint(&Guard), Kind::Activate, &Op, Some(&Page)).unwrap();
        let Attempt = IssueOnce(&Base, &Ledger, &Call, || Ok(()), Work());
        if Response == "Disconnect" {
            let mut Attempt = Box::pin(Attempt);
            assert!(futures_util::poll!(Attempt.as_mut()).is_pending());
            drop(Attempt);
        } else {
            let _Result = Attempt.await;
        }
        drop(Ledger);
        let Reopened = Ledger::Open(Home.path()).unwrap();
        let Prior = Reopened.Recall(&Call.Id);
        assert_eq!(
            Base.with_extension("hold").exists(),
            Response.starts_with("Verification")
        );
        if matches!(Response, "Done" | "VerificationAfter") {
            assert_eq!(
                Prior.Result.unwrap().Content,
                json!({"Applied":true,"Verified":true})
            );
            assert!(!Base.with_extension("pending").exists());
        } else {
            assert_eq!(Prior.Fault.unwrap().Unknown, Some(true));
            assert!(Base.with_extension("pending").exists());
            assert!(Change(&Base, Handoff::Return).await.is_err());
        }
        let _Repeated = IssueOnce(&Base, &Reopened, &Call, || Ok(()), Work()).await;
        assert_eq!(Driver.Count.load(Ordering::SeqCst), 1);
    }
}
