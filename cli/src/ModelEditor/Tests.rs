use super::*;
use crate::Messages::Message as M;
fn Body() -> Value {
    json!({"Id":"brain","Revision":2,"Instance":{"Id":"local"},"ProviderModel":"custom","ContextTokens":8192,"MaxOutputTokens":256,"Capabilities":["Chat"],"Parameters":{"future":{"nil":null,"off":false,"zero":0,"empty":[],"Max":18446744073709551615u64},"a/b":{"~":1}},"Recipe":{"Version":"1","Profile":"Agent","CatalogRevision":"older","Aliases":{"temperature":9},"RequestOptions":{"Headers":{"X-Key":{"SecretRef":"private/key"}},"Query":[{"Name":"mode","Value":{"Value":"a"}},{"Name":"mode","Value":{"Value":"b"}}]}}})
}
fn Draft() -> Draft {
    Draft {
        Kind: "Bindings".into(),
        Expected: 1,
        Body: Body(),
        Pending: false,
        Published: false,
    }
}
#[test]
fn NativeEditsPreserveUnrelatedFieldsAndDistinguishRemoveNullAndArrayOrder() {
    let mut Document = Body();
    let Future = Document["Parameters"]["future"].clone();
    assert_eq!(Future["Max"], u64::MAX);
    Change(&mut Document, "/Parameters/a~1b/~0", Some(Value::Null)).unwrap();
    Change(
        &mut Document,
        "/Recipe/RequestOptions/Query/-",
        Some(json!({"Name":"mode","Value":{"Value":"C"}})),
    )
    .unwrap();
    Change(&mut Document, "/Recipe/RequestOptions/Query/1", None).unwrap();
    assert_eq!(Document["Parameters"]["future"], Future);
    assert_eq!(
        Document["Recipe"]["RequestOptions"]["Query"][1]["Value"]["Value"],
        "C"
    );
    assert!(Document["Parameters"]["a/b"].get("~").unwrap().is_null());
    Change(&mut Document, "/Parameters/a~1b/~0", None).unwrap();
    assert!(Document["Parameters"]["a/b"].get("~").is_none());
    for Pointer in [
        "/Id",
        "/Revision",
        "/Parameters/missing/nested",
        "/Parameters/a~2b",
        "/Recipe/RequestOptions/Query/01",
        "/Recipe/RequestOptions/Query/9",
    ] {
        let Original = Document.clone();
        assert!(Change(&mut Document, Pointer, Some(json!(true))).is_err());
        assert_eq!(Document, Original);
    }
}
#[test]
fn PrivateDraftLockPendingIntentAndHostScopeSurviveReopen() {
    let Temp = tempfile::tempdir().unwrap();
    let mut Store = Store::Open(Temp.path(), "host-a").unwrap();
    let mut Draft = Draft();
    Validate(&Draft).unwrap();
    Draft.Pending = true;
    Store.Save(Some(Draft)).unwrap();
    assert!(Store::Open(Temp.path(), "host-a").is_err());
    assert!(Store::Open(Temp.path(), "host-b").unwrap().Draft.is_none());
    assert!(Store.Editable().is_err());
    assert!(Store.Replaceable().is_err());
    drop(Store);
    let Store = Store::Open(Temp.path(), "host-a").unwrap();
    let Draft = Store.Current().unwrap();
    assert!(Draft.Pending);
    assert_eq!(Draft.Body, Body());
    assert_eq!(Draft.Expected, 1);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for Entry in std::fs::read_dir(Temp.path()).unwrap() {
            assert_eq!(
                Entry.unwrap().metadata().unwrap().permissions().mode() & 0o077,
                0
            );
        }
    }
}
#[test]
fn TrilingualCliAndTerminalKeepJsonSpacesAndExplicitVersion() {
    for Language in ["en", "zh-Hans", "la"] {
        let Locale = Locale::New(Language);
        let Action = Terminal(
            &crate::App::Spelling::Slash(
                "/draft set /Parameters {\"Text\":\"salve mundi 世界\",\"Unknown\":[false,null,0]}",
            ),
            &Locale,
        )
        .unwrap();
        assert!(
            matches!(Action,Action::Draft(DraftAction::Set{Value,..}) if Value["Text"]=="salve mundi 世界"&&Value["Unknown"]==json!([false,null,0]))
        );
        assert!(
            matches!(Terminal(&crate::App::Spelling::Slash("/draft import bindings --file /tmp/path with spaces.json"),&Locale).unwrap(),Action::Draft(DraftAction::Import{File,..}) if File=="/tmp/path with spaces.json")
        );
        assert!(
            Cli(&Locale)
                .try_get_matches_from(["Draft", "Begin", "Bindings", "Brain"])
                .is_err()
        );
        assert!(Terminal("/model pin", &Locale).is_err());
        assert!(!Locale.T(M::RecipeEditorHelp).is_empty());
    }
}
#[test]
fn FullSchemaAndRevisionChecksRejectInvalidPublicationWithoutCatalogClamping() {
    let mut Draft = Draft();
    Validate(&Draft).unwrap();
    assert_eq!(Draft.Body["Recipe"]["Aliases"]["temperature"], 9);
    Draft.Body["Revision"] = json!(3);
    assert!(Validate(&Draft).is_err());
    Draft.Body["Revision"] = json!(2);
    Draft.Body["Instance"] = json!({"Id":"other","Revision":0});
    assert!(Validate(&Draft).is_err());
}

#[test]
fn RecoversPendingPublicationFromLegacyRecord() {
    let Directory = tempfile::tempdir().unwrap();
    let Scope = "MyHost";
    let mut Storage = Store::Open(Directory.path(), Scope).unwrap();
    Storage.Save(None).unwrap();
    drop(Storage);
    let Path = std::fs::read_dir(Directory.path())
        .unwrap()
        .map(|Entry| Entry.unwrap().path())
        .find(|Path| Path.extension().is_some_and(|Ext| Ext == "json"))
        .unwrap();
    let Body = Body();
    let Legacy = json!({"Version":1, "Scope":Scope, "Draft":{
        "Kind":"Bindings", "Expected":1, "Body":Body, "Pending":true, "published":false
    }});
    std::fs::write(&Path, Legacy.to_string()).unwrap();
    let mut Storage = Store::Open(Directory.path(), Scope).unwrap();
    let Draft = Storage.Current().unwrap();
    assert!(Draft.Pending);
    assert_eq!(Draft.Expected, 1);
    Storage.Save(Some(Draft)).unwrap();
    drop(Storage);
    let mut Saved: Value = serde_json::from_slice(&std::fs::read(&Path).unwrap()).unwrap();
    assert_eq!(Saved["Draft"]["Body"], Body);
    assert!(Saved.get("draft").is_none());
    Saved["Draft"]["pending"] = json!(false);
    let Ambiguous = Saved.to_string();
    std::fs::write(&Path, &Ambiguous).unwrap();
    assert!(Store::Open(Directory.path(), Scope).is_err());
    assert_eq!(std::fs::read_to_string(Path).unwrap(), Ambiguous);
}
