use ArmillaryCli::Workbench::{
    View, Workbench,
    Model::priority,
    Notification::{Notices, decide},
    Split::NavDirection,
    Store,
};
use ArmillaryProtocol::{AttentionEvent, AttentionItem};
use ratatui::layout::{Direction, Rect};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn session(id: &str) -> View {
    View::Session { session: id.into() }
}
fn item(kind: &str, subject: Value) -> AttentionItem {
    serde_json::from_value(json!({"id":format!("{kind}:{}", subject["sessionId"]),"sequence":"1","kind":kind,"subject":subject,"reason":"run.completed","sessionSequence":"4","createdAt":"2026-11-13T00:00:00Z"})).unwrap()
}

#[test]
fn theProtocolNotificationCasesHoldForTheTerminal() {
    let cases: Value = serde_json::from_str(include_str!(
        "../../vendor/armillaryProtocolRust/attentionNotifications.json"
    ))
    .unwrap();
    for case in cases["cases"].as_array().unwrap() {
        let event: AttentionEvent = serde_json::from_value(case["event"].clone()).unwrap();
        let decision = decide(&event, case["viewing"].as_str());
        assert_eq!(
            json!({"notify":decision.notify,"markSeen":decision.markSeen}),
            case["expected"],
            "{}",
            case["name"]
        );
    }
}

#[test]
fn closingPanesTabsAndSpacesOnlyClosesViews() {
    let mut workbench = Workbench::new(session("a"));
    workbench.split(Direction::Horizontal, session("b"));
    assert_eq!(workbench.focusedView(), Some(&session("b")));
    let area = Rect::new(0, 0, 120, 40);
    workbench.focusToward(NavDirection::Left, area);
    assert_eq!(workbench.focusedView(), Some(&session("a")));
    workbench.closePane();
    assert_eq!(workbench.focusedView(), Some(&session("b")));
    assert_eq!(workbench.activeTab().unwrap().views.len(), 1);
    // The last pane closes its tab and space; a fresh space shows attention.
    workbench.closePane();
    assert_eq!(workbench.spaces.len(), 1);
    assert_eq!(workbench.focusedView(), Some(&View::Attention));
}

#[test]
fn aSettledTabReturnsWhenItsSessionNeedsThePerson() {
    let mut workbench = Workbench::new(session("a"));
    let second = workbench.addTab(session("b")).unwrap();
    let first = workbench.spaces[0].tabs[0].id.clone();
    assert!(workbench.settle(&second, 1));
    // The shown tab hands over to the next listed one.
    assert_eq!(workbench.activeTab().unwrap().id, first);
    assert_eq!(workbench.listedTabs().len(), 1);
    let completed = item(
        "completed",
        json!({"kind":"run","sessionId":"b","runId":"r"}),
    );
    assert!(!workbench.recall(std::slice::from_ref(&completed)));
    let approval = item(
        "approval",
        json!({"kind":"approval","sessionId":"b","approvalId":"p","runId":"r"}),
    );
    assert!(workbench.recall(&[completed.clone(), approval.clone()]));
    assert_eq!(workbench.listedTabs().len(), 2);
    let tab = workbench.spaces[0].tab(&second).unwrap();
    assert_eq!(
        Workbench::rollup(tab, &[completed, approval]).map(|kind| priority(&kind)),
        Some(3)
    );
}

#[test]
fn jumpingFocusesThePaneShowingTheSubjectElseOpensOne() {
    let mut workbench = Workbench::new(session("a"));
    workbench.addTab(View::Run {
        session: "b".into(),
        run: "r".into(),
    });
    workbench.addTab(View::Attention);
    let approval = item(
        "approval",
        json!({"kind":"approval","sessionId":"b","approvalId":"p","runId":"r"}),
    );
    workbench.jump(&approval.subject);
    assert_eq!(
        workbench.focusedView(),
        Some(&View::Run {
            session: "b".into(),
            run: "r".into()
        })
    );
    // Nothing shows the job: the selected tab gains a pane for it.
    let job = item("failed", json!({"kind":"job","sessionId":"c","jobId":"j"}));
    let panes = workbench.activeTab().unwrap().views.len();
    workbench.jump(&job.subject);
    assert_eq!(workbench.activeTab().unwrap().views.len(), panes + 1);
    assert_eq!(
        workbench.focusedView(),
        Some(&View::Job {
            session: "c".into(),
            job: "j".into()
        })
    );
}

#[test]
fn aSavedWorkbenchReturnsAsItWasAndAnUnusableOneIsAFault() {
    let mut workbench = Workbench::new(session("a"));
    workbench.split(Direction::Vertical, View::GatewayUsage);
    let tab = workbench.addTab(session("b")).unwrap();
    workbench.settle(&tab, 7);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("workbench.json");
    Store::save(&path, &workbench).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    let restored = Store::load(&path).unwrap().unwrap();
    assert_eq!(
        Store::encode(&restored).unwrap(),
        Store::encode(&workbench).unwrap()
    );
    assert_eq!(restored.focusedView(), workbench.focusedView());
    // A new pane of the restored layout takes an id no pane holds.
    let mut restored = restored;
    restored.selectTab(&restored.spaces[0].tabs[0].id.clone());
    let pane = restored
        .split(Direction::Horizontal, View::Attention)
        .unwrap();
    assert_eq!(restored.activeTab().unwrap().views.len(), 3);
    assert!(pane.raw() > 2);

    assert!(
        Store::load(&directory.path().join("absent.json"))
            .unwrap()
            .is_none()
    );
    std::fs::write(&path, b"{\"version\":1,\"spaces\":[]").unwrap();
    assert_eq!(Store::load(&path).err().unwrap().code, "terminal.layout");
    let mut broken: Value = serde_json::from_slice(&Store::encode(&workbench).unwrap()).unwrap();
    broken["spaces"][0]["tabs"][0]["views"] = json!({});
    std::fs::write(&path, serde_json::to_vec(&broken).unwrap()).unwrap();
    assert_eq!(Store::load(&path).err().unwrap().code, "terminal.layout");
}

#[test]
fn noticesShowOneAtATimeAndGiveWayWhenTheirItemGoes() {
    let start = Instant::now();
    let mut notices = Notices::default();
    let approval = item(
        "approval",
        json!({"kind":"approval","sessionId":"a","approvalId":"p","runId":"r"}),
    );
    let completed = item(
        "completed",
        json!({"kind":"run","sessionId":"b","runId":"r"}),
    );
    notices.push(approval.clone(), start);
    notices.push(completed.clone(), start);
    assert_eq!(notices.visible().unwrap().id, approval.id);
    assert_eq!(notices.waiting(), 1);
    // A notice of what needs the person stays eight seconds.
    notices.tick(start + Duration::from_secs(7));
    assert_eq!(notices.visible().unwrap().id, approval.id);
    notices.tick(start + Duration::from_secs(8));
    assert_eq!(notices.visible().unwrap().id, completed.id);
    notices.retire(&completed.id, start + Duration::from_secs(9));
    assert!(notices.visible().is_none());
    for index in 0..12 {
        let mut queued = completed.clone();
        queued.id = format!("q{index}");
        notices.push(queued, start);
    }
    assert_eq!(notices.waiting(), 8);
}

/// Runs one shared workbench case: its steps from its start view.
fn play(case: &Value) -> Workbench {
    let view = |value: &Value| -> View { serde_json::from_value(value.clone()).unwrap() };
    let text = |step: &Value, key: &str| step[key].as_str().unwrap().to_owned();
    let mut workbench = Workbench::new(view(&case["start"]));
    for step in case["steps"].as_array().unwrap() {
        match step["op"].as_str().unwrap() {
            "split" => {
                let direction = match step["direction"].as_str().unwrap() {
                    "horizontal" => Direction::Horizontal,
                    _ => Direction::Vertical,
                };
                workbench.split(direction, view(&step["view"]));
            }
            "show" => workbench.show(view(&step["view"])),
            "reveal" => workbench.reveal(view(&step["view"])),
            "closePane" => workbench.closePane(),
            "addTab" => {
                workbench.addTab(view(&step["view"]));
            }
            "addSpace" => {
                workbench.addSpace(view(&step["view"]));
            }
            "cycleTab" => workbench.cycleTab(step["offset"].as_i64().unwrap() as isize),
            "cycleSpace" => workbench.cycleSpace(step["offset"].as_i64().unwrap() as isize),
            "closeTab" => workbench.closeTab(&text(step, "tab")),
            "closeSpace" => workbench.closeSpace(&text(step, "space")),
            "selectTab" => {
                workbench.selectTab(&text(step, "tab"));
            }
            "settle" => {
                workbench.settle(&text(step, "tab"), step["now"].as_u64().unwrap());
            }
            "recall" => {
                let items: Vec<AttentionItem> =
                    serde_json::from_value(step["items"].clone()).unwrap();
                workbench.recall(&items);
            }
            "jump" => workbench.jump(&serde_json::from_value(step["subject"].clone()).unwrap()),
            other => panic!("unknown step {other}"),
        }
    }
    workbench
}
/// What both clients must agree on after a case: the saved layout, the focused view and the listed tabs.
fn outcome(workbench: &Workbench) -> Value {
    json!({
        "saved": serde_json::from_slice::<Value>(&Store::encode(workbench).unwrap()).unwrap(),
        "focused": workbench.focusedView(),
        "listed": workbench.listedTabs().iter().map(|tab| tab.id.clone()).collect::<Vec<_>>(),
    })
}
#[test]
fn theSharedWorkbenchCasesHold() {
    let cases: Value = serde_json::from_str(include_str!("../../fixtures/workbench.json")).unwrap();
    for case in cases["cases"].as_array().unwrap() {
        assert_eq!(outcome(&play(case)), case["expected"], "{}", case["name"]);
    }
}
