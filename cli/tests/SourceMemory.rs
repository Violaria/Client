use ArmillaryCli::{Locale, Messages::Message, SourceMemory};
#[cfg(feature = "embedded")]
use ArmillaryCli::{
    Ports::{ClientPort, Command, ConfigCommand},
    SourceMemory::Output,
};
#[cfg(feature = "embedded")]
use serde_json::Value;
use serde_json::json;

#[test]
fn memoryHelpAndContextObservationCoverThreeLanguagesAndExactSources() {
    let context = json!({"sessionId":"s","runId":"run","queryMessageId":"user","queryDigest":"0".repeat(64),"queryTruncated":false,"recalls":[],"contributions":[{"grantId":"g","exportId":"e","evidenceDigest":"1".repeat(64),"acceptedSequence":1,"sources":[{"space":{"authority":"local","spaceId":"personal"},"sourceId":"note","revision":1,"epoch":1,"digest":"2".repeat(64)}],"disconnect":"omit"}]});
    for language in ["en", "zh-Hans", "la"] {
        let locale = Locale::new(language);
        let mut command = SourceMemory::cli(&locale);
        let help = command.render_long_help().to_string();
        assert!(help.contains(&locale.t(Message::SourceMemoryTitle)));
        assert!(help.contains("relay") && help.contains("search") && help.contains("rebuild"));
        let text = SourceMemory::context(&context, &locale).unwrap().unwrap();
        assert!(text.contains("run") && text.contains("g"));
        assert!(text.contains(&locale.t(Message::SourceMemoryContribution {
            grant: "g",
            sources: "1",
            policy: "omit"
        })));
    }
}
#[cfg(feature = "embedded")]
#[tokio::test]
async fn cliImportRebuildSearchReadAndDeleteUseEmbeddedArchiveWorkers() {
    let dir = tempfile::tempdir().unwrap();
    let host = ArmillaryHost::Host::open(
        serde_json::from_value(
            json!({"dataDir":dir.path().join("data"),"workspaces":{"w":dir.path()}}),
        )
        .unwrap(),
        ArmillaryHost::HostExtensions::default(),
    )
    .await
    .unwrap();
    host.publishConfig(&ArmillaryHost::Caller::LocalOwner,"memoryArchives",0,json!({"id":"archive","revision":1,"identity":{"authority":host.hostId,"spaceId":"personal"},"scope":{"kind":"personal","key":"owner"},"workspaceIds":["w"],"maxSourceBytes":4096,"maxTotalBytes":65536,"maxVersions":100})).await.unwrap();
    let port = ClientPort::Embedded(host);
    let original = "观测原文：port 41871; numerus Saturni 63925.";
    std::fs::write(dir.path().join("note.txt"), original).unwrap();
    std::fs::write(dir.path().join("build.json"),json!({"operationId":"rebuild-once","chunking":{"maxBytes":256,"overlapBytes":32,"maxChunks":64}}).to_string()).unwrap();
    async fn execute(port: &ClientPort, operation: &str, extra: &[&str]) -> Value {
        let locale = Locale::new("en");
        let args = [
            vec![
                "memory",
                operation,
                "--archive",
                "archive",
                "--workspace",
                "w",
            ],
            extra.to_vec(),
        ]
        .concat();
        let matches = SourceMemory::cli(&locale)
            .try_get_matches_from(args)
            .unwrap();
        match SourceMemory::execute(port, &matches, "fixture")
            .await
            .unwrap()
        {
            Output::Data(value) => value,
            Output::Run { .. } => panic!("unexpected Run"),
        }
    }
    let path = dir.path().join("note.txt").to_string_lossy().into_owned();
    let source = execute(
        &port,
        "import",
        &["--file", &path, "--source", "note", "--key", "import-once"],
    )
    .await;
    assert_eq!(
        source,
        execute(
            &port,
            "import",
            &["--file", &path, "--source", "note", "--key", "import-once"]
        )
        .await
    );
    let buildPath = dir.path().join("build.json").to_string_lossy().into_owned();
    assert_eq!(
        execute(&port, "rebuild", &["--file", &buildPath]).await["state"],
        "ready"
    );
    let page = execute(
        &port,
        "search",
        &["--query", "41871", "--key", "recall-once"],
    )
    .await;
    assert!(
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["content"].as_str().unwrap().contains("41871"))
    );
    assert_eq!(
        execute(&port, "read", &["--source", "note"]).await["document"]["content"],
        original
    );
    execute(
        &port,
        "delete",
        &[
            "--source",
            "note",
            "--expected",
            "1",
            "--key",
            "delete-once",
        ],
    )
    .await;
    assert!(
        execute(&port, "read", &["--source", "note"])
            .await
            .get("document")
            .is_none()
    );
    let status = execute(&port, "status", &[]).await;
    assert!(status["indexes"]["items"].is_array());
    assert!(
        port.request(Command::Config(ConfigCommand::List("memorySpaces".into())))
            .await
            .unwrap()
            .as_array()
            .is_some()
    );
    port.shutdown().await;
}
