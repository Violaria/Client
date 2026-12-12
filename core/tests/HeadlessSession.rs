//! A second client observes the same Host contract without the terminal crate.
use ArmillaryClientCore::SessionProjection::SessionState;
use ArmillaryProtocol::Event;
use serde_json::{Value, json};

fn Snapshot(Cursor: &str) -> Value {
    json!({"Session":{"Id":"s","State":"Active","Recipe":{"Id":"Agent","Revision":1},
        "WorkspaceId":"w","CreatedAt":"now","Cursor":Cursor,"Lifetime":"Persistent","Activity":"Idle"},
        "Cursor":Cursor,"Messages":[],"Runs":[],"Approvals":[]})
}
fn Delta(Session: &str, Sequence: u64, Text: &str) -> Event {
    serde_json::from_value(
        json!({"ProtocolVersion":"3.0","SessionId":Session,"RunId":"r",
        "Sequence":Sequence.to_string(),"EventId":format!("{Session}:{Sequence}"),
        "Type":"Model.Text","Payload":{"Text":Text}}),
    )
    .unwrap()
}
#[test]
fn HeadlessClientRecoversAGapAndIgnoresReplay() {
    let (mut View, Cursor) = SessionState::FromSnapshot(Snapshot("1"), "s").unwrap();
    assert_eq!(Cursor, 1);
    assert!(View.ApplyEvent(Delta("s", 2, "First")).unwrap());
    assert!(!View.ApplyEvent(Delta("s", 2, "First")).unwrap());
    assert_eq!(View.Partial()["r"].0, "First");
    assert_eq!(
        View.ApplyEvent(Delta("s", 4, "Late")).unwrap_err().Code,
        "Events.Gap"
    );
    assert_eq!(
        View.ApplyEvent(Delta("Other", 3, "Foreign"))
            .unwrap_err()
            .Code,
        "Events.Session"
    );
    assert_eq!(View.Snapshot()["Cursor"], "2");
    View.ReplaceSnapshot(Snapshot("3")).unwrap();
    assert!(View.Partial().is_empty());
    assert!(View.ApplyEvent(Delta("s", 4, "Resumed")).unwrap());
    assert_eq!(View.Partial()["r"].0, "Resumed");
    assert_eq!(View.Snapshot()["Session"]["Cursor"], "4");
}

#[test]
fn ReplyKeepsThePreviewThatWasShown() {
    use ArmillaryClientCore::{
        Ports::{Command, SessionCommand},
        PresentedApproval::Approval,
    };
    let mut View = json!({"Id":"original","Preview":{"Digest":"a".repeat(64)}});
    let Shown = Approval::FromView(&View).unwrap();
    View["Id"] = json!("replaced");
    View["Preview"]["Digest"] = json!("b".repeat(64));
    let Command::Session(SessionCommand::Approve {
        Approval,
        PreviewDigest,
        Answers,
        ..
    }) = Shown.Decide("Approve", None, Some(vec!["person's answer".into()]))
    else {
        panic!("Expected an approval");
    };
    assert_eq!(Approval, "original");
    assert_eq!(PreviewDigest, Some("a".repeat(64)));
    assert_eq!(Answers, Some(vec!["person's answer".into()]));
    assert!(Approval::FromView(&json!({"Id":"original", "Preview":{}})).is_err());
}

#[test]
fn IndependentViewsRetainEachOthersProfileChanges() {
    use ArmillaryClientCore::ClientSettings::{ReadSettings, UpdateSettingsAt};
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
