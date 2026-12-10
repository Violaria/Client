//! A second client observes the same Host contract without the terminal crate.
use ArmillaryClient::SessionProjection::SessionState;
use ArmillaryProtocol::Event;
use serde_json::{Value, json};

fn Snapshot(Cursor: &str) -> Value {
    json!({"session":{"id":"s","state":"active","recipe":{"id":"agent","revision":1},
        "workspaceId":"w","createdAt":"now","cursor":Cursor,"lifetime":"persistent","activity":"idle"},
        "cursor":Cursor,"messages":[],"runs":[],"approvals":[]})
}
fn Delta(Session: &str, Sequence: u64, Text: &str) -> Event {
    serde_json::from_value(
        json!({"protocolVersion":"2.0","sessionId":Session,"runId":"r",
        "sequence":Sequence.to_string(),"eventId":format!("{Session}:{Sequence}"),
        "type":"model.text","payload":{"text":Text}}),
    )
    .unwrap()
}
#[test]
fn HeadlessClientRecoversAGapAndIgnoresReplay() {
    let (mut View, Cursor) = SessionState::FromSnapshot(Snapshot("1"), "s").unwrap();
    assert_eq!(Cursor, 1);
    assert!(View.ApplyEvent(Delta("s", 2, "first")).unwrap());
    assert!(!View.ApplyEvent(Delta("s", 2, "first")).unwrap());
    assert_eq!(View.Partial()["r"].0, "first");
    assert_eq!(
        View.ApplyEvent(Delta("s", 4, "late")).unwrap_err().code,
        "events.gap"
    );
    assert_eq!(
        View.ApplyEvent(Delta("other", 3, "foreign"))
            .unwrap_err()
            .code,
        "events.session"
    );
    assert_eq!(View.Snapshot()["cursor"], "2");
    View.ReplaceSnapshot(Snapshot("3")).unwrap();
    assert!(View.Partial().is_empty());
    assert!(View.ApplyEvent(Delta("s", 4, "resumed")).unwrap());
    assert_eq!(View.Partial()["r"].0, "resumed");
    assert_eq!(View.Snapshot()["session"]["cursor"], "4");
}

#[test]
fn ReplyKeepsThePreviewThatWasShown() {
    use ArmillaryClient::{
        Ports::{Command, SessionCommand},
        PresentedApproval::Approval,
    };
    let mut View = json!({"id":"original","preview":{"digest":"a".repeat(64)}});
    let Shown = Approval::FromView(&View).unwrap();
    View["id"] = json!("replaced");
    View["preview"]["digest"] = json!("b".repeat(64));
    let Command::Session(SessionCommand::Approve {
        approval,
        previewDigest,
        answers,
        ..
    }) = Shown.Decide("approve", None, Some(vec!["person's answer".into()]))
    else {
        panic!("Expected an approval");
    };
    assert_eq!(approval, "original");
    assert_eq!(previewDigest, Some("a".repeat(64)));
    assert_eq!(answers, Some(vec!["person's answer".into()]));
    assert!(Approval::FromView(&json!({"id":"original", "preview":{}})).is_err());
}

#[test]
fn IndependentViewsRetainEachOthersProfileChanges() {
    use ArmillaryClient::ClientSettings::{ReadSettings, UpdateSettingsAt};
    let Directory = tempfile::tempdir().unwrap();
    let FileName = Directory.path().join("client.json");
    std::fs::write(
        &FileName,
        br#"{"selectedSessions":{"OldHost":"OldSession"}}"#,
    )
    .unwrap();
    std::thread::scope(|Scope| {
        Scope.spawn(|| {
            UpdateSettingsAt(&FileName, |Settings| Settings.Language = Some("la".into())).unwrap()
        });
        Scope.spawn(|| {
            UpdateSettingsAt(&FileName, |Settings| {
                Settings
                    .SelectedSessions
                    .insert("NewHost".into(), "NewSession".into());
            })
            .unwrap()
        });
    });
    let Stored = ReadSettings(&FileName).unwrap();
    assert_eq!(Stored.Language.as_deref(), Some("la"));
    assert_eq!(Stored.SelectedSessions["OldHost"], "OldSession");
    assert_eq!(Stored.SelectedSessions["NewHost"], "NewSession");
}
