use super::Submission::*;
use serde_json::json;
#[test]
fn CompactionIntentIsDurableAndRetriesPreserveTheOriginalSelector() {
    let Empty = json!({});
    let Request = RunRequest("/compact Keep paths".into(), None, Some(&Empty)).unwrap();
    assert_eq!(Request.Input, "/compact");
    assert_eq!(
        Request.Compaction.as_ref().unwrap().Instructions.as_deref(),
        Some("Keep paths")
    );
    assert_eq!(crate::Context::Draft(&Request), "/compact Keep paths");
    let Literal = RunRequest("//compact literal".into(), None, Some(&Empty)).unwrap();
    assert!(Literal.Compaction.is_none());
    assert_eq!(Literal.Input, "/compact literal");
    let Snapshot = json!({"Runs":[{"Id":"r","Compaction":{"Instructions":"original"}}]});
    let Retry = RunRequest("Edited".into(), Some("R".into()), Some(&Snapshot)).unwrap();
    assert_eq!(
        Retry.Compaction.unwrap().Instructions.as_deref(),
        Some("Original")
    );
    let Dir = tempfile::tempdir().unwrap();
    {
        let Submission = Submission::Open(Dir.path(), "Host", "s").unwrap();
        Submission
            .Prepare(Request.clone(), Some("Key".into()))
            .unwrap();
    }
    let Submission = Submission::Open(Dir.path(), "Host", "s").unwrap();
    assert_eq!(Submission.Pending().unwrap().unwrap().Request, Request);
    let Changed = RunRequest("/compact changed".into(), None, Some(&Empty)).unwrap();
    assert_eq!(
        Submission.Prepare(Changed, None).unwrap_err().Code,
        "Submission.Pending"
    );
    assert_eq!(Submission.Pending().unwrap().unwrap().Key, "Key");
}
