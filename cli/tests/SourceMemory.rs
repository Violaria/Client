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
fn MemoryHelpAndContextObservationCoverThreeLanguagesAndExactSources() {
    let Context = json!({"SessionId":"s","RunId":"Run","QueryMessageId":"User","QueryDigest":"0".repeat(64),"QueryTruncated":false,"Recalls":[],"Contributions":[{"GrantId":"g","ExportId":"e","EvidenceDigest":"1".repeat(64),"AcceptedSequence":1,"Sources":[{"Space":{"Authority":"local","SpaceId":"Personal"},"SourceId":"note","Revision":1,"Epoch":1,"Digest":"2".repeat(64)}],"Disconnect":"Omit"}]});
    for Language in ["en", "zh-Hans", "la"] {
        let Locale = Locale::New(Language);
        let mut Command = SourceMemory::Cli(&Locale);
        let Help = Command.render_long_help().to_string();
        assert!(Help.contains(&Locale.T(Message::SourceMemoryTitle)));
        assert!(Help.contains("Relay") && Help.contains("Search") && Help.contains("Rebuild"));
        let Text = SourceMemory::Context(&Context, &Locale).unwrap().unwrap();
        assert!(Text.contains("Run") && Text.contains("G"));
        assert!(Text.contains(&Locale.T(Message::SourceMemoryContribution {
            Grant: "G",
            Sources: "1",
            Policy: "Omit"
        })));
    }
}
#[cfg(feature = "embedded")]
#[tokio::test]
async fn CliImportRebuildSearchReadAndDeleteUseEmbeddedArchiveWorkers() {
    let Dir = tempfile::tempdir().unwrap();
    let Host = ArmillaryHost::Host::Open(
        serde_json::from_value(
            json!({"DataDir":Dir.path().join("data"),"Workspaces":{"w":Dir.path()}}),
        )
        .unwrap(),
        ArmillaryHost::HostExtensions::default(),
    )
    .await
    .unwrap();
    Host.PublishConfig(&ArmillaryHost::Caller::LocalOwner,"MemoryArchives",0,json!({"Id":"archive","Revision":1,"Identity":{"Authority":Host.HostId,"SpaceId":"Personal"},"Scope":{"Kind":"Personal","Key":"owner"},"WorkspaceIds":["w"],"MaxSourceBytes":4096,"MaxTotalBytes":65536,"MaxVersions":100})).await.unwrap();
    let Port = ClientPort::Embedded(Host);
    let Original = "观测原文：port 41871; numerus Saturni 63925.";
    std::fs::write(Dir.path().join("note.txt"), Original).unwrap();
    std::fs::write(Dir.path().join("build.json"),json!({"OperationId":"rebuild-once","Chunking":{"MaxBytes":256,"OverlapBytes":32,"MaxChunks":64}}).to_string()).unwrap();
    async fn Execute(Port: &ClientPort, Operation: &str, Extra: &[&str]) -> Value {
        let Locale = Locale::New("en");
        let Args = [
            vec![
                "Memory",
                Operation,
                "--archive",
                "Archive",
                "--workspace",
                "W",
            ],
            Extra.to_vec(),
        ]
        .concat();
        let Matches = SourceMemory::Cli(&Locale)
            .try_get_matches_from(Args)
            .unwrap();
        match SourceMemory::Execute(Port, &Matches, "Fixture")
            .await
            .unwrap()
        {
            Output::Data(Value) => Value,
            Output::Run { .. } => panic!("unexpected Run"),
        }
    }
    let Path = Dir.path().join("note.txt").to_string_lossy().into_owned();
    let Source = Execute(
        &Port,
        "Import",
        &["--file", &Path, "--source", "Note", "--key", "import-once"],
    )
    .await;
    assert_eq!(
        Source,
        Execute(
            &Port,
            "Import",
            &["--file", &Path, "--source", "Note", "--key", "import-once"]
        )
        .await
    );
    let BuildPath = Dir.path().join("build.json").to_string_lossy().into_owned();
    assert_eq!(
        Execute(&Port, "Rebuild", &["--file", &BuildPath]).await["State"],
        "Ready"
    );
    let Page = Execute(
        &Port,
        "Search",
        &["--query", "41871", "--key", "recall-once"],
    )
    .await;
    assert!(
        Page["Items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|Item| Item["Content"].as_str().unwrap().contains("41871"))
    );
    assert_eq!(
        Execute(&Port, "Read", &["--source", "Note"]).await["Document"]["Content"],
        Original
    );
    Execute(
        &Port,
        "Delete",
        &[
            "--source",
            "Note",
            "--expected",
            "1",
            "--key",
            "delete-once",
        ],
    )
    .await;
    assert!(
        Execute(&Port, "Read", &["--source", "Note"])
            .await
            .get("Document")
            .is_none()
    );
    let Status = Execute(&Port, "Status", &[]).await;
    assert!(Status["Indexes"]["Items"].is_array());
    assert!(
        Port.Request(Command::Config(ConfigCommand::List("MemorySpaces".into())))
            .await
            .unwrap()
            .as_array()
            .is_some()
    );
    Port.Shutdown().await;
}
