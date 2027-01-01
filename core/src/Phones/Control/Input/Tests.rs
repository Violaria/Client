use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

pub(super) const Legacy: &str = r#"{"Registration":"12345678-1234-4123-8123-1234567890ab","Identity":"fixture","Configuration":{"Device":"lab","Name":"Lab","Target":"emulator-1","Isolated":true,"Kind":"Emulator","Applications":[{"Package":"org.armillary.fixture","Actions":["Observe","Tap"]}]}}"#;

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
    fn Prepare<'a>(&'a self, Endpoint: Endpoint<'a>, Input: Intent) -> Outcome<Issue<'a>> {
        if Input.Command["Action"] != "Tap" {
            return Err(Deny());
        }
        assert_eq!(Input.Command["Target"], 0);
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
    for Action in [
        PhoneAction::Observe,
        PhoneAction::Launch,
        PhoneAction::OpenChat,
        PhoneAction::SendMessage,
        PhoneAction::Checkout,
        PhoneAction::Bill,
    ] {
        assert!(!Ordinary(&Action));
    }
    for Action in [
        PhoneAction::Tap,
        PhoneAction::Swipe,
        PhoneAction::Input,
        PhoneAction::Key,
    ] {
        assert!(Ordinary(&Action));
    }
}

#[tokio::test]
async fn StaleTargetsAndLateRevocationNeverIssue() {
    let Home = tempfile::tempdir().unwrap();
    let Base = Paths(Home.path(), "fixture");
    let Ledger = Ledger::Open(Home.path()).unwrap();
    let Guard = Interrupt::Guard {
        Channel: Default::default(),
        CallId: "",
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
    assert!(ControlCommand(&Driver, Endpoint(&Guard), &Op, &Page).is_err());
    Op.Action = PhoneAction::Tap;
    let Work = ControlCommand(&Driver, Endpoint(&Guard), &Op, &Page).unwrap();
    let Result = IssueOnce(&Base, &Ledger, &Call(), || Err(Stale()), Work)
        .await
        .unwrap();
    assert_eq!(Result.Fault.unwrap().Code, "Phone.Stale");
    Op.Reference = Some("changed".into());
    for Candidate in [&Driver as &dyn Driver, &Android::Bridge] {
        assert!(ControlCommand(Candidate, Endpoint(&Guard), &Op, &Page).is_err());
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
            Channel: Default::default(),
            CallId: "",
            Base: &Base,
            Registration: "local",
            Policy: None,
        };
        let Recording = Recording {
            Count: AtomicUsize::new(0),
            Response: "Done",
        };
        let Candidate: &dyn Driver = if Explicit {
            &Android::Bridge
        } else {
            &Recording
        };
        let (Op, Page) = Button();
        let Work = ControlCommand(Candidate, Endpoint(&Guard), &Op, &Page).unwrap();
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
            Channel: Default::default(),
            CallId: "",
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
        let Work = || ControlCommand(&Driver, Endpoint(&Guard), &Op, &Page).unwrap();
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

#[cfg(unix)]
#[tokio::test]
async fn PhoneOnlyCycle() {
    use crate::Screens::Discovery;
    use std::os::unix::fs::PermissionsExt;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let Home = tempfile::tempdir().unwrap();
    // Never change the test runner's environment or invoke a real device.
    const Stub: &str = "#!/bin/sh\nprintf 'INSTRUMENTATION_RESULT: Reply=IkRvbmUi\\nINSTRUMENTATION_CODE: -1\\n'\n";
    if std::env::var_os("ARMILLARY_TEST_FRAME_PIPE").is_none() {
        let Script = Home.path().join("adb");
        std::fs::write(&Script, Stub).unwrap();
        std::fs::set_permissions(Script, std::fs::Permissions::from_mode(0o700)).unwrap();
        let Exit = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "Phones::Control::Input::Tests::PhoneOnlyCycle"])
            .env("ARMILLARY_TEST_FRAME_PIPE", "1")
            .env("PATH", Home.path())
            .output()
            .unwrap();
        assert!(
            Exit.status.success() && String::from_utf8_lossy(&Exit.stdout).contains("1 passed"),
            "{} {}",
            String::from_utf8_lossy(&Exit.stdout),
            String::from_utf8_lossy(&Exit.stderr)
        );
        return;
    }
    let Only = std::env::var_os("PATH").unwrap();
    assert_eq!(std::env::split_paths(&Only).count(), 1);
    assert_eq!(
        std::fs::read_to_string(Path::new(&Only).join("adb")).unwrap(),
        Stub
    );
    let Socket = Home.path().join("sample.sock");
    let Listener = tokio::net::UnixListener::bind(&Socket).unwrap();
    let Frames = tokio::spawn(async move {
        for Number in 1..=2 {
            let (mut Client, _) = Listener.accept().await.unwrap();
            let mut Query = String::new();
            BufReader::new(&mut Client)
                .read_line(&mut Query)
                .await
                .unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(&Query).unwrap()["Mode"],
                "Frame"
            );
            let Reply = json!({"Frame":Number,"Width":17,"Height":23});
            Client
                .write_all(Reply.to_string().as_bytes())
                .await
                .unwrap();
        }
    });
    let Policy:Controls::Controls=serde_json::from_value(json!({"Activity":"example.Main","Elements":[],
        "Display":{"Socket":Socket,"Areas":[{"Activity":"example.Main","Top":0,"Bottom":1000,"Left":0,"Right":1000}]}})).unwrap();
    let mut Data: Value = serde_json::from_str(Legacy).unwrap();
    Data["Configuration"]["Adapter"] =
        json!({"ApplicationSha256":"a".repeat(64),"BridgeSha256":"b".repeat(64),"Controls":Policy});
    let mut Split = Data.clone();
    let C = &mut Split["Configuration"];
    let mut Other = C["Adapter"].clone();
    Other["Controls"].as_object_mut().unwrap().remove("Display");
    C["Adapter"] = json!({"org.armillary.fixture": C["Adapter"], "example.other":Other});
    C["Applications"]
        .as_array_mut()
        .unwrap()
        .push(json!({"Package":"example.other","Actions":["Observe","Input","Launch"]}));
    let Separate: Binding = serde_json::from_value(Split).unwrap();
    assert!(Registry::HasDisplay(&Separate, &[]));
    assert!(Paste::Paste.Discover(&Separate).await.is_empty());
    assert!(Launcher::Launcher.Discover(&Separate).await.is_empty());
    let mut B: Binding = serde_json::from_value(Data).unwrap();
    B.Configuration.Applications[0]
        .Actions
        .push(PhoneAction::Input);
    assert_eq!(Paste::Paste.Discover(&B).await.len(), 1);
    assert!(Launcher::Launcher.Discover(&B).await.is_empty());
    B.Configuration.Applications[0]
        .Actions
        .push(PhoneAction::Launch);
    let Entries = Launcher::Launcher.Discover(&B).await;
    assert_eq!(Entries.len(), 1);
    assert!(Entries[0].Capabilities.Applications);
    let Part = |Driver: &str| json!({"Driver":Driver,"Endpoint":B.Registration,"Settings":{}});
    let mut Request = super::super::Tests::Request();
    Request.Screen = Some(
        serde_json::from_value(
            json!({"TargetId":Request.PhoneId,"Revision":1,"BindingRevision":1,"Name":"Lab",
        "Source":Part(Picture::Picture.Id()),"Input":Part(Android::Bridge.Id()),"Extras":[]}),
        )
        .unwrap(),
    );
    let Base = Paths(Home.path(), "lease");
    let Permit = Permit::Acquire(&Base, LeaseTime).unwrap();
    for Mode in ["DryRun", "Guide"] {
        let mut Preview = Request.clone();
        Preview
            .Screen
            .as_mut()
            .unwrap()
            .Input
            .Settings
            .insert("OperationMode".into(), Mode.into());
        let mut Screen = Connected::Open(&B, &Preview, &Permit, &Base, "sample", &Runs::default())
            .await
            .unwrap();
        assert!(Screen.Input.is_none());
        let mut Op:PhoneOperation=serde_json::from_value(json!({"PhoneId":Request.PhoneId,"Package":Lab,"ConnectionId":Request.ConnectionId,"Generation":1,"Action":"Observe"})).unwrap();
        assert!(Screen.Admit(&Op.Action, Some(&Op)).is_ok());
        for Action in [
            PhoneAction::Tap,
            PhoneAction::Swipe,
            PhoneAction::Input,
            PhoneAction::Key,
            PhoneAction::Launch,
            PhoneAction::SendMessage,
        ] {
            Op.Action = Action;
            assert!(Screen.Admit(&Op.Action, Some(&Op)).is_err());
        }
    }
    let mut Connected = Connected::Open(&B, &Request, &Permit, &Base, "sample", &Runs::default())
        .await
        .unwrap();
    let Guard = Interrupt::Guard {
        Channel: Default::default(),
        CallId: "",
        Base: Home.path(),
        Registration: &B.Registration,
        Policy: Some(&Policy),
    };
    let Link = uuid::Uuid::new_v4().to_string();
    for Number in 1..=2 {
        let Data = Connected
            .Sample(Policy.Display.as_ref().unwrap(), 0, "sample", 0)
            .await
            .unwrap();
        assert_eq!(Data["Frame"], Number);
        let View = Observation::New("view".into());
        let Op:PhoneOperation=serde_json::from_value(json!({"Action":"Tap","PhoneId":Request.PhoneId,"Package":Lab,
            "ConnectionId":Link,"Generation":1,"ObservationId":View.Id,"Gesture":{"Point":{"X":500,"Y":500}}})).unwrap();
        Connected.Observe(&View.Id, (17, 23)).unwrap();
        let Page = Page {
            Package: Lab.into(),
            Visual: Some(Data),
            Business: None,
            Viewed: false,
            View,
        };
        let Delivery = Connected
            .Prepare(Endpoint(&Guard), Write::Legacy(&Op), Some(&Page))
            .unwrap()
            .await;
        assert!(matches!(Delivery, Delivery::Verified));
        assert!(
            Connected
                .Prepare(Endpoint(&Guard), Write::Legacy(&Op), Some(&Page))
                .is_err()
        );
    }
    LaunchCycle(&B, &Guard, &Base, &Permit, Request, Connected).await;
    Frames.await.unwrap();
}

#[cfg(unix)]
async fn LaunchCycle(
    B: &Binding,
    Guard: &Interrupt::Guard<'_>,
    Base: &Path,
    Permit: &Permit,
    mut Launch: PhoneDispatch,
    mut Connected: Connected,
) {
    use crate::Screens::Discovery;
    // A grant alone does not select the component. A selected component
    // also requires a fresh response from a bridge that supports Launch.

    Launch.Action = PhoneAction::Launch;
    Launch.Generation = Some(1);
    let View = Observation::New("current".into());
    let Page = Page {
        Package: Lab.into(),
        Visual: Some(json!({})),
        Business: None,
        Viewed: false,
        View,
    };
    let Step: ScreenStep = serde_json::from_value(json!({"Version":"1",
        "TargetId":Launch.PhoneId, "ConnectionId":Launch.ConnectionId, "Generation":1,
        "Frame":{"Number":1,"ObservationId":Page.View.Id,"Width":17,"Height":23,"Space":"FramePixels"},
        "Action":{"Kind":"Open","Application":Lab}})).unwrap();
    Launch.Step = Some(Step.clone());
    let mut Other = Launch.clone();
    Other.Package = "example.other".into();
    assert!(Payload(&Other).is_err());
    assert!(Payload(&Launch).unwrap().is_none());
    Connected.Frame = Some(Step.Frame.clone());
    assert!(
        Connected
            .Prepare(
                Endpoint(Guard),
                Write::Step(&Launch.Package, &Step),
                Some(&Page)
            )
            .is_err()
    );
    Launch.Screen.as_mut().unwrap().Extras.push(
        serde_json::from_value(
            json!({"Driver":Launcher::Launcher.Id(),"Endpoint":B.Registration,"Settings":{}}),
        )
        .unwrap(),
    );
    let mut Current = super::Connected::Open(B, &Launch, Permit, Base, "sample", &Runs::default())
        .await
        .unwrap();
    for (Support, Fresh) in [(false, true), (true, false), (true, true)] {
        Current
            .ControlPoint(&json!({"Launcher":Support}))
            .await
            .unwrap();
        let mut F = Step.Frame.clone();
        if !Fresh {
            F.Number += 1;
        }
        Current.Frame = Some(F);
        Current.Admit(&Launch.Action, None).unwrap();
        {
            let Issue = Current.Prepare(
                Endpoint(Guard),
                Write::Step(&Launch.Package, &Step),
                Some(&Page),
            );
            if Support && Fresh {
                assert!(matches!(Issue.unwrap().await, Delivery::Verified));
            } else {
                assert!(Issue.is_err());
            }
        }
        assert!(Current.Frame.is_none());
    }
}
