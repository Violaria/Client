use super::*;

pub(super) fn Request() -> PhoneDispatch {
    PhoneDispatch {
        BindingRevision: None,
        Screen: None,
        PhoneId: "one".into(),
        Registration: Uuid::new_v4().to_string(),
        ConnectionId: Uuid::new_v4().to_string(),
        Owner: "alice".into(),
        Package: Lab.into(),
        Action: PhoneAction::Observe,
        Operation: None,
        Step: None,
        Phase: "Acquire".into(),
        Generation: None,
        DeadlineMs: chrono::Utc::now().timestamp_millis() as u64 + 10_000,
    }
}

#[tokio::test]
async fn TwoPhonesRunIndependentlyButHostsAndOwnersCannotShare() {
    let Home = tempfile::tempdir().unwrap();
    let A = Paths(Home.path(), "a");
    let B = Paths(Home.path(), "b");
    let First = Slot::default();
    let Second = Slot::default();
    let mut Owner = First.Lease.lock().await;
    let mut Other = Second.Lease.lock().await;
    let mut Call = Request();
    let mut OtherApp = Request();
    OtherApp.Package = "org.example.other".into();
    OtherApp.Owner = "another".into();
    let Id = First.Apply(&mut Owner, &A, &Call).unwrap();
    assert!(First.Lease.try_lock().is_err());
    assert_eq!(
        First.Apply(&mut Owner, &A, &Request()).unwrap_err().Code,
        "Phone.Busy"
    );
    assert_eq!(
        Second.Apply(&mut Other, &A, &OtherApp).unwrap_err().Code,
        "Phone.Busy"
    );
    Second.Apply(&mut Other, &B, &Request()).unwrap();
    assert_eq!(Status(&A), PhoneState::Busy);
    assert_eq!(Status(&B), PhoneState::Busy);
    Call.Phase = "Renew".into();
    Call.Generation = Some(Id);
    First.Apply(&mut Owner, &A, &Call).unwrap();
    for Mutated in [
        PhoneDispatch {
            Owner: "bob".into(),
            ..Call.clone()
        },
        PhoneDispatch {
            PhoneId: "two".into(),
            ..Call.clone()
        },
        PhoneDispatch {
            Generation: Some(Id + 1),
            ..Call.clone()
        },
        PhoneDispatch {
            ConnectionId: "old".into(),
            ..Call.clone()
        },
    ] {
        assert_eq!(
            First.Apply(&mut Owner, &A, &Mutated).unwrap_err().Code,
            "Phone.Stale"
        );
    }
    Owner.as_mut().unwrap().Permit.Until = Instant::now();
    assert_eq!(
        First.Apply(&mut Owner, &A, &Call).unwrap_err().Code,
        "Phone.Stale"
    );
    assert_eq!(Status(&A), PhoneState::Connected);
    let New = First.Apply(&mut Owner, &A, &Request()).unwrap();
    assert!(New > Id);
    assert!(First.Apply(&mut Owner, &A, &Call).is_err());
    let Release = PhoneDispatch {
        Generation: Some(New),
        Phase: "Release".into(),
        ConnectionId: Owner.as_ref().unwrap().ConnectionId.clone(),
        ..Call
    };
    First.Apply(&mut Owner, &A, &Release).unwrap();
    assert_eq!(Status(&A), PhoneState::Connected);
}

#[tokio::test]
async fn HandoffFencesOldCallsAndRequiresFreshObservation() {
    let Home = tempfile::tempdir().unwrap();
    let Base = Paths(Home.path(), "a");
    let Old = Connection(&Base, "boot/3").unwrap();
    let Stream = Slot::default();
    let mut Call = Request();
    let Id = Stream
        .Apply(&mut *Stream.Lease.lock().await, &Base, &Call)
        .unwrap();
    Call.Generation = Some(Id);
    Call.Phase = "Execute".into();
    Change(&Base, Handoff::Pause).await.unwrap();
    assert_eq!(Status(&Base), PhoneState::Human);
    assert!(
        Stream
            .Apply(&mut *Stream.Lease.lock().await, &Base, &Call)
            .is_err()
    );
    Change(&Base, Handoff::Takeover).await.unwrap();
    assert!(Stream.Lease.lock().await.is_none());
    assert!(Claim(&Base, &Request()).is_err());
    Change(&Base, Handoff::Return).await.unwrap();
    assert_ne!(Old, Connection(&Base, "boot/3").unwrap());
    let mut Held = Stream.Lease.lock().await;
    assert!(Stream.Apply(&mut Held, &Base, &Request()).unwrap() > Id);
    assert!(Held.as_ref().unwrap().Page.is_none());
    assert_eq!(
        Stream.Apply(&mut Held, &Base, &Call).unwrap_err().Code,
        "Phone.Stale"
    );
}

#[tokio::test]
async fn UnknownDeliverySurvivesRestartAndBlocksReturn() {
    let Home = tempfile::tempdir().unwrap();
    let Base = Paths(Home.path(), "a");
    let Ledger = Ledger::Open(Home.path()).unwrap();
    assert!(matches!(Ledger.Begin("action").unwrap(), Entry::Begun));
    crate::Durable::ReplaceFile(&Base.with_extension("pending"), b"action").unwrap();
    drop(Ledger);
    let Reopened = Ledger::Open(Home.path()).unwrap();
    assert_eq!(Reopened.Recall("action").Fault.unwrap().Unknown, Some(true));
    assert!(matches!(Reopened.Begin("action").unwrap(), Entry::Known(_)));
    assert!(Claim(&Base, &Request()).is_err());
    assert!(Change(&Base, Handoff::Takeover).await.is_err());
    assert!(Change(&Base, Handoff::Return).await.is_err());
    assert_eq!(Status(&Base), PhoneState::Human);
    assert_eq!(Reopened.Recall("late").Fault.unwrap().Unknown, None);
    assert!(matches!(Reopened.Begin("late").unwrap(), Entry::Known(_)));
}

#[test]
fn RejectStaleDeadlinesPagesAndUnobservedTargets() {
    let mut Call = Request();
    Fresh(&Call).unwrap();
    for Deadline in [0, u64::MAX] {
        Call.DeadlineMs = Deadline;
        assert_eq!(Fresh(&Call).unwrap_err().Code, "Phone.Stale");
    }
    let mut Action: PhoneOperation = serde_json::from_value(json!({
        "Action":"Tap","PhoneId":"one","Package":Lab,"Generation":1,
        "ConnectionId":"current","ObservationId":"page", "Reference":"target"
    }))
    .unwrap();
    let View = || Page {
        Package: Lab.into(),
        Visual: None,
        Business: None,
        Viewed: false,
        View: Observation {
            Id: "page".into(),
            Revision: "digest".into(),
            Until: Instant::now() + Duration::from_secs(1),
            Targets: HashMap::from([("target".to_string(), 0)]),
        },
    };
    assert_eq!(Pages::Target(&Action, &View()).unwrap(), Some(0));
    assert!(CommandFor(&Action, Some(View())).is_err());
    Action.Package = "org.example.other".into();
    assert!(Pages::Target(&Action, &View()).is_err());
    Action.Package = Lab.into();
    assert!(CommandFor(&Action, None).is_err());
    assert!(
        CommandFor(
            &Action,
            Some(Page {
                View: Observation {
                    Until: Instant::now(),
                    ..View().View
                },
                ..View()
            })
        )
        .is_err()
    );
    Action.Reference = Some("foreign".into());
    assert!(CommandFor(&Action, Some(View())).is_err());
}

#[test]
fn VisualGesturesRequireASeparateFreshObservation() {
    let mut Action: PhoneOperation = serde_json::from_value(json!({
        "Action":"Tap","PhoneId":"one","Package":"example.app","Generation":1,
        "ConnectionId":"current","ObservationId":"page","Gesture":{"Point":{"X":10,"Y":50}}
    }))
    .unwrap();
    let Policy: Controls::Controls = serde_json::from_value(json!({
        "Activity":"example.Main","Elements":[],
        "Display":{"Socket":std::env::temp_dir().join("screen.sock"),"Areas":[
            {"Activity":"example.Main","Top":50,"Bottom":950,"Left":0,"Right":1000}]}
    }))
    .unwrap();
    let View = |Visual| {
        Some(Page {
            Package: "example.app".into(),
            Business: None,
            Viewed: false,
            Visual,
            View: Observation {
                Id: "page".into(),
                Revision: "digest".into(),
                Until: Instant::now() + Duration::from_secs(5),
                Targets: HashMap::new(),
            },
        })
    };
    let Screen = || View(Some(json!({"Area":0})));
    assert!(Visual::Target(&Action, &View(None).unwrap(), Some(&Policy)).is_err());
    assert!(Visual::Target(&Action, &Screen().unwrap(), None).is_err());
    assert!(Pages::Target(&Action, &Screen().unwrap()).is_err());
    assert!(Visual::Target(&Action, &Screen().unwrap(), Some(&Policy)).is_ok());
    Action.ObservationId = Some("old".into());
    assert!(Visual::Target(&Action, &Screen().unwrap(), Some(&Policy)).is_err());
}

#[test]
fn ControlPointCannotBeRedirected() {
    let mut Action: PhoneOperation = serde_json::from_value(json!({
        "Action":"Tap","PhoneId":"one","Package":"example.app","Generation":1,
        "ConnectionId":"current","Gesture":{"Point":{"X":120,"Y":240}}
    }))
    .unwrap();
    let Policy: Controls::Controls = serde_json::from_value(json!({
        "Activity":"example.Main","Elements":[],
        "Display":{"Socket":std::env::temp_dir().join("screen.sock"),"Areas":[
            {"Activity":"example.Main","Top":50,"Bottom":950,"Left":0,"Right":1000}]}
    }))
    .unwrap();
    let View = Observation::New("revision".into());
    Action.ObservationId = Some(View.Id.clone());
    let Page = Page {
        Package: Action.Package.clone(),
        Business: None,
        Viewed: false,
        View,
        Visual: Some(json!({"Area":0,"ControlPoint":{"X":121,"Y":240}})),
    };
    assert_eq!(
        Visual::Target(&Action, &Page, Some(&Policy))
            .err()
            .unwrap()
            .Code,
        "Phone.Stale"
    );
}

#[tokio::test]
async fn StopIsBoundToOneActiveDispatchAndNeverReused() {
    let Slot = Slot::default();
    assert!(Slot.ActionVersion().is_none());
    let Ready = Slot.RunAction(Box::pin(async { Input::Delivery::Verified }));
    assert!(matches!(Ready.await, Input::Delivery::Verified));
    assert!(Slot.ActionVersion().is_none());
    let mut Previous = String::new();
    for _ in 0..2 {
        let Action = Slot.RunAction(Box::pin(std::future::pending()));
        tokio::pin!(Action);
        assert!(futures_util::poll!(&mut Action).is_pending());
        let Version = Slot.ActionVersion().unwrap();
        assert_ne!(Version, Previous);
        assert_eq!(Slot.StopAction(&Previous).unwrap_err().Code, "Phone.Stale");
        assert_eq!(Slot.ActionVersion().unwrap(), Version);
        Slot.StopAction(&Version).unwrap();
        assert!(matches!(Action.await, Input::Delivery::Unconfirmed));
        assert!(Slot.ActionVersion().is_none());
        assert!(Slot.StopAction(&Version).is_err());
        Previous = Version;
    }
}
