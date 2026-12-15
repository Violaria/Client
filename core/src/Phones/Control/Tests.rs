use super::*;

fn Request() -> PhoneDispatch {
    PhoneDispatch {
        BindingRevision: None,
        PhoneId: "one".into(),
        Registration: Uuid::new_v4().to_string(),
        ConnectionId: Uuid::new_v4().to_string(),
        Owner: "alice".into(),
        Package: Lab.into(),
        Action: PhoneAction::Observe,
        Operation: None,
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
    let mut Owner = First.0.lock().await;
    let mut Other = Second.0.lock().await;
    let mut Call = Request();
    let mut OtherApp = Request();
    OtherApp.Package = "org.example.other".into();
    OtherApp.Owner = "another".into();
    let Id = First.Apply(&mut Owner, &A, &Call).unwrap();
    assert!(First.0.try_lock().is_err());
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
        .Apply(&mut *Stream.0.lock().await, &Base, &Call)
        .unwrap();
    Call.Generation = Some(Id);
    Call.Phase = "Execute".into();
    Change(&Base, Handoff::Pause).await.unwrap();
    assert_eq!(Status(&Base), PhoneState::Human);
    assert!(
        Stream
            .Apply(&mut *Stream.0.lock().await, &Base, &Call)
            .is_err()
    );
    Change(&Base, Handoff::Takeover).await.unwrap();
    assert!(Stream.0.lock().await.is_none());
    assert!(Claim(&Base, &Request()).is_err());
    Change(&Base, Handoff::Return).await.unwrap();
    assert_ne!(Old, Connection(&Base, "boot/3").unwrap());
    let mut Held = Stream.0.lock().await;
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
        Business: None,
        Viewed: false,
        View: Observation {
            Id: "page".into(),
            Revision: "digest".into(),
            Until: Instant::now() + Duration::from_secs(1),
            Targets: HashMap::from([("target".to_string(), 0)]),
        },
    };
    assert_eq!(CommandFor(&Action, Some(View())).unwrap()["Target"], 0);
    Action.Package = "org.example.other".into();
    assert!(CommandFor(&Action, Some(View())).is_err());
    Action.Package = Lab.into();
    Action.Action = PhoneAction::Screenshot;
    let Crop = CommandFor(&Action, Some(View())).unwrap();
    assert_eq!(Crop["Action"], "Screenshot");
    assert_eq!(Crop["Target"], 0);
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
