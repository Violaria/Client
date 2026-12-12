use ArmillaryCli::Workbench::Split::{Direction, Rect};
use ArmillaryCli::Workbench::{
    Model::Priority,
    Notification::{Decide, Notices},
    Split::NavDirection,
    Store, View, Workbench,
};
use ArmillaryProtocol::{AttentionEvent, AttentionItem};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn Session(Id: &str) -> View {
    View::Session { Session: Id.into() }
}
fn Item(Kind: &str, Subject: Value) -> AttentionItem {
    serde_json::from_value(json!({"Id":format!("{Kind}:{}", Subject["SessionId"]),"Sequence":"1","Kind":Kind,"Subject":Subject,"Reason":"Run.Completed","SessionSequence":"4","CreatedAt":"2026-11-13T00:00:00Z"})).unwrap()
}

#[test]
fn TheProtocolNotificationCasesHoldForTheTerminal() {
    let Cases: Value = serde_json::from_str(include_str!(
        "../../vendor/armillaryProtocolRust/attentionNotifications.json"
    ))
    .unwrap();
    for Case in Cases["Cases"].as_array().unwrap() {
        let Event: AttentionEvent = serde_json::from_value(Case["Event"].clone()).unwrap();
        let Decision = Decide(&Event, Case["Viewing"].as_str());
        assert_eq!(
            json!({"Notify":Decision.Notify,"MarkSeen":Decision.MarkSeen}),
            Case["Expected"],
            "{}",
            Case["Name"]
        );
    }
}

#[test]
fn ClosingPanesTabsAndSpacesOnlyClosesViews() {
    let mut Workbench = Workbench::New(Session("A"));
    Workbench.Split(Direction::Horizontal, Session("B"));
    assert_eq!(Workbench.FocusedView(), Some(&Session("B")));
    let Area = Rect::New(0, 0, 120, 40);
    Workbench.FocusToward(NavDirection::Left, Area);
    assert_eq!(Workbench.FocusedView(), Some(&Session("A")));
    Workbench.ClosePane();
    assert_eq!(Workbench.FocusedView(), Some(&Session("B")));
    assert_eq!(Workbench.ActiveTab().unwrap().Views.len(), 1);
    // The last pane closes its tab and space; a fresh space shows attention.
    Workbench.ClosePane();
    assert_eq!(Workbench.Spaces.len(), 1);
    assert_eq!(Workbench.FocusedView(), Some(&View::Attention));
}

#[test]
fn ASettledTabReturnsWhenItsSessionNeedsThePerson() {
    let mut Workbench = Workbench::New(Session("A"));
    let Second = Workbench.AddTab(Session("B")).unwrap();
    let First = Workbench.Spaces[0].Tabs[0].Id.clone();
    assert!(Workbench.Settle(&Second, 1));
    // The shown tab hands over to the next listed one.
    assert_eq!(Workbench.ActiveTab().unwrap().Id, First);
    assert_eq!(Workbench.ListedTabs().len(), 1);
    let Completed = Item(
        "Completed",
        json!({"Kind":"Run","SessionId":"B","RunId":"R"}),
    );
    assert!(!Workbench.Recall(std::slice::from_ref(&Completed)));
    let Approval = Item(
        "Approval",
        json!({"Kind":"Approval","SessionId":"B","ApprovalId":"p","RunId":"R"}),
    );
    assert!(Workbench.Recall(&[Completed.clone(), Approval.clone()]));
    assert_eq!(Workbench.ListedTabs().len(), 2);
    let Tab = Workbench.Spaces[0].Tab(&Second).unwrap();
    assert_eq!(
        Workbench::Rollup(Tab, &[Completed, Approval]).map(|Kind| Priority(&Kind)),
        Some(3)
    );
}

#[test]
fn JumpingFocusesThePaneShowingTheSubjectElseOpensOne() {
    let mut Workbench = Workbench::New(Session("A"));
    Workbench.AddTab(View::Run {
        Session: "B".into(),
        Run: "R".into(),
    });
    Workbench.AddTab(View::Attention);
    let Approval = Item(
        "Approval",
        json!({"Kind":"Approval","SessionId":"B","ApprovalId":"p","RunId":"R"}),
    );
    Workbench.Jump(&Approval.Subject);
    assert_eq!(
        Workbench.FocusedView(),
        Some(&View::Run {
            Session: "B".into(),
            Run: "R".into()
        })
    );
    // Nothing shows the job: the selected tab gains a pane for it.
    let Job = Item("Failed", json!({"Kind":"Job","SessionId":"C","JobId":"J"}));
    let Panes = Workbench.ActiveTab().unwrap().Views.len();
    Workbench.Jump(&Job.Subject);
    assert_eq!(Workbench.ActiveTab().unwrap().Views.len(), Panes + 1);
    assert_eq!(
        Workbench.FocusedView(),
        Some(&View::Job {
            Session: "C".into(),
            Job: "J".into()
        })
    );
}

#[test]
fn ASavedWorkbenchReturnsAsItWasAndAnUnusableOneIsAFault() {
    let mut Workbench = Workbench::New(Session("A"));
    Workbench.Split(Direction::Vertical, View::GatewayUsage);
    let Tab = Workbench.AddTab(Session("B")).unwrap();
    Workbench.Settle(&Tab, 7);
    let Directory = tempfile::tempdir().unwrap();
    let Path = Directory.path().join("workbench.json");
    Store::Save(&Path, &Workbench).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&Path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    let Restored = Store::Load(&Path).unwrap().unwrap();
    assert_eq!(
        Store::Encode(&Restored).unwrap(),
        Store::Encode(&Workbench).unwrap()
    );
    assert_eq!(Restored.FocusedView(), Workbench.FocusedView());
    // A new pane of the restored layout takes an id no pane holds.
    let mut Restored = Restored;
    Restored.SelectTab(&Restored.Spaces[0].Tabs[0].Id.clone());
    let Pane = Restored
        .Split(Direction::Horizontal, View::Attention)
        .unwrap();
    assert_eq!(Restored.ActiveTab().unwrap().Views.len(), 3);
    assert!(Pane.Raw() > 2);

    assert!(
        Store::Load(&Directory.path().join("absent.json"))
            .unwrap()
            .is_none()
    );
    std::fs::write(&Path, b"{\"Version\":1,\"Spaces\":[]").unwrap();
    assert_eq!(Store::Load(&Path).err().unwrap().Code, "Terminal.Layout");
    let mut Broken: Value = serde_json::from_slice(&Store::Encode(&Workbench).unwrap()).unwrap();
    Broken["Spaces"][0]["Tabs"][0]["Views"] = json!({});
    std::fs::write(&Path, serde_json::to_vec(&Broken).unwrap()).unwrap();
    assert_eq!(Store::Load(&Path).err().unwrap().Code, "Terminal.Layout");
}

#[test]
fn NoticesShowOneAtATimeAndGiveWayWhenTheirItemGoes() {
    let Start = Instant::now();
    let mut Notices = Notices::default();
    let Approval = Item(
        "Approval",
        json!({"Kind":"Approval","SessionId":"a","ApprovalId":"p","RunId":"R"}),
    );
    let Completed = Item(
        "Completed",
        json!({"Kind":"Run","SessionId":"B","RunId":"R"}),
    );
    Notices.Push(Approval.clone(), Start);
    Notices.Push(Completed.clone(), Start);
    assert_eq!(Notices.Visible().unwrap().Id, Approval.Id);
    assert_eq!(Notices.Waiting(), 1);
    // A notice of what needs the person stays eight seconds.
    Notices.Tick(Start + Duration::from_secs(7));
    assert_eq!(Notices.Visible().unwrap().Id, Approval.Id);
    Notices.Tick(Start + Duration::from_secs(8));
    assert_eq!(Notices.Visible().unwrap().Id, Completed.Id);
    Notices.Retire(&Completed.Id, Start + Duration::from_secs(9));
    assert!(Notices.Visible().is_none());
    for Index in 0..12 {
        let mut Queued = Completed.clone();
        Queued.Id = format!("q{Index}");
        Notices.Push(Queued, Start);
    }
    assert_eq!(Notices.Waiting(), 8);
}

/// Runs one shared workbench case: its steps from its start view.
fn Play(Case: &Value) -> Workbench {
    let View = |Value: &Value| -> View { serde_json::from_value(Value.clone()).unwrap() };
    let Text = |Step: &Value, Key: &str| Step[Key].as_str().unwrap().to_owned();
    let mut Workbench = Workbench::New(View(&Case["Start"]));
    for Step in Case["Steps"].as_array().unwrap() {
        match Step["Op"].as_str().unwrap() {
            "Split" => {
                let Direction = match Step["Direction"].as_str().unwrap() {
                    "Horizontal" => Direction::Horizontal,
                    _ => Direction::Vertical,
                };
                Workbench.Split(Direction, View(&Step["View"]));
            }
            "Show" => Workbench.Show(View(&Step["View"])),
            "Reveal" => Workbench.Reveal(View(&Step["View"])),
            "ClosePane" => Workbench.ClosePane(),
            "AddTab" => {
                Workbench.AddTab(View(&Step["View"]));
            }
            "AddSpace" => {
                Workbench.AddSpace(View(&Step["View"]));
            }
            "CycleTab" => Workbench.CycleTab(Step["Offset"].as_i64().unwrap() as isize),
            "CycleSpace" => Workbench.CycleSpace(Step["Offset"].as_i64().unwrap() as isize),
            "CloseTab" => Workbench.CloseTab(&Text(Step, "Tab")),
            "CloseSpace" => Workbench.CloseSpace(&Text(Step, "Space")),
            "SelectTab" => {
                Workbench.SelectTab(&Text(Step, "Tab"));
            }
            "Settle" => {
                Workbench.Settle(&Text(Step, "Tab"), Step["Now"].as_u64().unwrap());
            }
            "Recall" => {
                let Items: Vec<AttentionItem> =
                    serde_json::from_value(Step["Items"].clone()).unwrap();
                Workbench.Recall(&Items);
            }
            "Jump" => Workbench.Jump(&serde_json::from_value(Step["Subject"].clone()).unwrap()),
            Other => panic!("unknown step {Other}"),
        }
    }
    Workbench
}
/// What both clients must agree on after a case: the saved layout, the focused view and the listed tabs.
fn Outcome(Workbench: &Workbench) -> Value {
    json!({
        "Saved": serde_json::from_slice::<Value>(&Store::Encode(Workbench).unwrap()).unwrap(),
        "Focused": Workbench.FocusedView(),
        "Listed": Workbench.ListedTabs().iter().map(|Tab| Tab.Id.clone()).collect::<Vec<_>>(),
    })
}
#[test]
fn TheSharedWorkbenchCasesHold() {
    let Cases: Value = serde_json::from_str(include_str!("../../fixtures/workbench.json")).unwrap();
    for Case in Cases["Cases"].as_array().unwrap() {
        assert_eq!(Outcome(&Play(Case)), Case["Expected"], "{}", Case["Name"]);
    }
}
