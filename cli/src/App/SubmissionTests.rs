use super::Submission::*;
use serde_json::json;
#[test]
fn compactionIntentIsDurableAndRetriesPreserveTheOriginalSelector() {
    let empty = json!({});
    let request = runRequest("/compact Keep paths".into(), None, Some(&empty)).unwrap();
    assert_eq!(request.input, "/compact");
    assert_eq!(
        request.compaction.as_ref().unwrap().instructions.as_deref(),
        Some("Keep paths")
    );
    assert_eq!(crate::Context::draft(&request), "/compact Keep paths");
    let literal = runRequest("//compact literal".into(), None, Some(&empty)).unwrap();
    assert!(literal.compaction.is_none());
    assert_eq!(literal.input, "/compact literal");
    let snapshot = json!({"runs":[{"id":"r","compaction":{"instructions":"original"}}]});
    let retry = runRequest("edited".into(), Some("r".into()), Some(&snapshot)).unwrap();
    assert_eq!(
        retry.compaction.unwrap().instructions.as_deref(),
        Some("original")
    );
    let dir = tempfile::tempdir().unwrap();
    {
        let submission = Submission::open(dir.path(), "host", "s").unwrap();
        submission
            .prepare(request.clone(), Some("key".into()))
            .unwrap();
    }
    let submission = Submission::open(dir.path(), "host", "s").unwrap();
    assert_eq!(submission.pending().unwrap().unwrap().request, request);
    let changed = runRequest("/compact changed".into(), None, Some(&empty)).unwrap();
    assert_eq!(
        submission.prepare(changed, None).unwrap_err().code,
        "submission.pending"
    );
    assert_eq!(submission.pending().unwrap().unwrap().key, "key");
}
