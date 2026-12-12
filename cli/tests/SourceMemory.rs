use ArmillaryCli::{Locale, Messages::Message, SourceMemory};
use serde_json::json;

#[test]
fn MemoryHelpAndContextObservationCoverThreeLanguagesAndExactSources() {
    let Context = json!({"SessionId":"s","RunId":"Run","QueryMessageId":"User","QueryDigest":"0".repeat(64),"QueryTruncated":false,"Recalls":[],"Contributions":[{"GrantId":"G","ExportId":"e","EvidenceDigest":"1".repeat(64),"AcceptedSequence":1,"Sources":[{"Space":{"Authority":"local","SpaceId":"Personal"},"SourceId":"note","Revision":1,"Epoch":1,"Digest":"2".repeat(64)}],"Disconnect":"Omit"}]});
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
