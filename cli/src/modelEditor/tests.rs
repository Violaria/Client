use super::*;
use crate::messages::Message as M;
fn body() -> Value {
    json!({"id":"brain","revision":2,"instance":{"id":"local","revision":7},"providerModel":"custom","contextTokens":8192,"maxOutputTokens":256,"capabilities":["chat"],"parameters":{"future":{"nil":null,"off":false,"zero":0,"empty":[],"max":18446744073709551615u64},"a/b":{"~":1}},"recipe":{"version":"1","profile":"agent","catalogRevision":"older","aliases":{"temperature":9},"requestOptions":{"headers":{"X-Key":{"secretRef":"private/key"}},"query":[{"name":"mode","value":{"value":"a"}},{"name":"mode","value":{"value":"b"}}]}}})
}
fn draft() -> Draft {
    Draft {
        kind: "bindings".into(),
        expected: 1,
        body: body(),
        pending: false,
        published: false,
    }
}
#[test]
fn nativeEditsPreserveUnrelatedFieldsAndDistinguishRemoveNullAndArrayOrder() {
    let mut document = body();
    let future = document["parameters"]["future"].clone();
    change(&mut document, "/parameters/a~1b/~0", Some(Value::Null)).unwrap();
    change(
        &mut document,
        "/recipe/requestOptions/query/-",
        Some(json!({"name":"mode","value":{"value":"c"}})),
    )
    .unwrap();
    change(&mut document, "/recipe/requestOptions/query/1", None).unwrap();
    assert_eq!(document["parameters"]["future"], future);
    assert_eq!(
        document["recipe"]["requestOptions"]["query"][1]["value"]["value"],
        "c"
    );
    assert!(document["parameters"]["a/b"].get("~").unwrap().is_null());
    change(&mut document, "/parameters/a~1b/~0", None).unwrap();
    assert!(document["parameters"]["a/b"].get("~").is_none());
    for pointer in [
        "/id",
        "/revision",
        "/parameters/missing/nested",
        "/parameters/a~2b",
        "/recipe/requestOptions/query/01",
        "/recipe/requestOptions/query/9",
    ] {
        let original = document.clone();
        assert!(change(&mut document, pointer, Some(json!(true))).is_err());
        assert_eq!(document, original);
    }
}
#[test]
fn privateDraftLockPendingIntentAndHostScopeSurviveReopen() {
    let temp = tempfile::tempdir().unwrap();
    let mut store = Store::open(temp.path(), "host-a").unwrap();
    let mut draft = draft();
    validate(&draft).unwrap();
    draft.pending = true;
    store.save(Some(draft)).unwrap();
    assert!(Store::open(temp.path(), "host-a").is_err());
    assert!(Store::open(temp.path(), "host-b").unwrap().draft.is_none());
    assert!(store.editable().is_err());
    assert!(store.replaceable().is_err());
    drop(store);
    let store = Store::open(temp.path(), "host-a").unwrap();
    let draft = store.current().unwrap();
    assert!(draft.pending);
    assert_eq!(draft.body, body());
    assert_eq!(draft.expected, 1);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for entry in std::fs::read_dir(temp.path()).unwrap() {
            assert_eq!(
                entry.unwrap().metadata().unwrap().permissions().mode() & 0o077,
                0
            );
        }
    }
}
#[test]
fn trilingualCliAndTerminalKeepJsonSpacesAndExplicitVersion() {
    for language in ["en", "zh-Hans", "la"] {
        let locale = Locale::new(language);
        let action = terminal(
            "/draft set /parameters {\"text\":\"salve mundi 世界\",\"unknown\":[false,null,0]}",
            &locale,
        )
        .unwrap();
        assert!(
            matches!(action,Action::Draft(DraftAction::Set{value,..}) if value["text"]=="salve mundi 世界"&&value["unknown"]==json!([false,null,0]))
        );
        assert!(
            matches!(terminal("/draft import bindings --file /tmp/path with spaces.json",&locale).unwrap(),Action::Draft(DraftAction::Import{file,..}) if file=="/tmp/path with spaces.json")
        );
        assert!(
            cli(&locale)
                .try_get_matches_from(["draft", "begin", "bindings", "brain"])
                .is_err()
        );
        assert!(terminal("/model pin", &locale).is_err());
        assert!(!locale.t(M::RecipeEditorHelp).is_empty());
    }
}
#[test]
fn fullSchemaAndRevisionChecksRejectInvalidPublicationWithoutCatalogClamping() {
    let mut draft = draft();
    validate(&draft).unwrap();
    assert_eq!(draft.body["recipe"]["aliases"]["temperature"], 9);
    draft.body["revision"] = json!(3);
    assert!(validate(&draft).is_err());
    draft.body["revision"] = json!(2);
    draft.body["instance"] = json!({"id":"other","revision":0});
    assert!(validate(&draft).is_err());
}
