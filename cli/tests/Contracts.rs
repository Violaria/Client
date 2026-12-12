#[path = "Support/TestExecutable.rs"]
mod TestExecutable;
use ArmillaryCli::{
    FormatDate, Locale,
    Transport::{Projection, SseDecoder},
};
use fluent_bundle::FluentArgs;
use serde_json::{Value, json};
#[test]
fn SharedFluentAndNumericFormatVectors() {
    let Fixtures: Value =
        serde_json::from_str(include_str!("../../fixtures/locales.json")).unwrap();
    for Vector in Fixtures["messages"].as_array().unwrap() {
        let Locale = Locale::New(Vector["language"].as_str().unwrap());
        let mut Args = FluentArgs::new();
        for (Key, Value) in Vector["args"].as_object().unwrap() {
            if let Some(Number) = Value.as_u64() {
                Args.set(Key, Number);
            } else {
                Args.set(Key, Value.as_str().unwrap());
            }
        }
        assert_eq!(
            Locale
                .Format(Vector["key"].as_str().unwrap(), &Args)
                .unwrap(),
            Vector["text"].as_str().unwrap()
        );
    }
    for Vector in Fixtures["dates"].as_array().unwrap() {
        assert_eq!(
            FormatDate(Vector["input"].as_str().unwrap()).unwrap(),
            Vector["text"].as_str().unwrap()
        );
    }
    assert!(
        Locale::New("la")
            .Format("Missing", &FluentArgs::new())
            .is_err()
    );
    assert!(
        Locale::New("la")
            .Format("runEnded", &FluentArgs::new())
            .is_err()
    );
}
#[test]
fn SharedProjectionContracts() {
    let Fixtures: Value = serde_json::from_str(include_str!("../../fixtures/events.json")).unwrap();
    for Fixture in Fixtures.as_array().unwrap() {
        let mut Projection = Projection {
            Session: "s".into(),
            Cursor: Fixture["cursor"].as_str().unwrap().parse().unwrap(),
        };
        let Event=serde_json::from_value(json!({"ProtocolVersion":"3.0","SessionId":"s","Sequence":Fixture["sequence"],"EventId":format!("s:{}",Fixture["sequence"].as_str().unwrap()),"Type":Fixture["type"],"Payload":{},"future":true})).unwrap();
        match Fixture["result"].as_str().unwrap() {
            "error" => assert!(Projection.Accept(&Event).is_err()),
            "duplicate" => assert!(!Projection.Accept(&Event).unwrap()),
            "accepted" => assert!(Projection.Accept(&Event).unwrap()),
            Other => panic!("Unknown fixture outcome: {Other}"),
        }
    }
}
#[test]
fn FragmentedUtf8EventsAndTruncatedFrames() {
    let Event = json!({"ProtocolVersion":"3.0","SessionId":"s","Sequence":"1","EventId":"s:1","Type":"Model.Text","Payload":{"Text":"你好 ☾"}});
    let Frame = format!("id: s:1\nevent: armillary\ndata: {Event}\n\n");
    let mut Decoder = SseDecoder::default();
    let mut Events = Vec::new();
    for Byte in Frame.as_bytes() {
        Events.extend(Decoder.Push(&[*Byte]).unwrap());
    }
    assert_eq!(Events.len(), 1);
    assert_eq!(serde_json::to_value(&Events[0]).unwrap(), Event);
    let mut Truncated = SseDecoder::default();
    assert!(
        Truncated
            .Push(&Frame.as_bytes()[..Frame.len() - 2])
            .unwrap()
            .is_empty()
    );
    assert!(SseDecoder::default().Push(&[255, 10]).is_err());
}
#[test]
fn CliHelpIsLocalizedAndMachineIdentityIsStable() {
    for (Language, Label) in [("en", "Usage"), ("zh-Hans", "用法"), ("la", "Usus")] {
        let Output = TestExecutable::Command()
            .args(["--lang", Language, "--help"])
            .output()
            .unwrap();
        assert!(Output.status.success());
        let Help = String::from_utf8(Output.stdout).unwrap();
        assert!(Help.contains(Label));
        assert!(Help.contains("Armillary CLI"));
        assert!(!Help.contains("浑仪"));
        assert!(!Help.contains("[default:"));
        if Language != "en" {
            assert!(!Help.contains("Usage:"));
            assert!(!Help.contains("Options:"));
        }
    }
    assert_eq!(unicode_width::UnicodeWidthStr::width("会话"), 4);
}

/// Runs the binary with its settings in an empty directory.
fn Armillary(Arguments: &[&str]) -> std::process::Output {
    let Settings = tempfile::tempdir().unwrap();
    TestExecutable::Command()
        .args(Arguments)
        .env("XDG_CONFIG_HOME", Settings.path())
        .env("XDG_STATE_HOME", Settings.path())
        .output()
        .unwrap()
}
#[test]
fn JsonUsageErrorIsOneFaultOnStandardOutputWithExitTwo() {
    for (Arguments, Parameter, Named) in [
        (
            vec!["--json", "Session", "List", "--bogus-option"],
            "Argument",
            "--bogus-option",
        ),
        (
            vec!["Session", "List", "--token-file", "t", "--json"],
            "Argument",
            "--token-file",
        ),
        (vec!["--json", "Sessions"], "Command", "Sessions"),
        (
            vec!["--json", "Approval", "Decide", "A", "Maybe"],
            "Value",
            "Maybe",
        ),
    ] {
        let Output = Armillary(&Arguments);
        assert_eq!(Output.status.code(), Some(2), "{Arguments:?}");
        assert!(Output.stderr.is_empty(), "{Arguments:?}");
        let Text = String::from_utf8(Output.stdout).unwrap();
        assert_eq!(Text.lines().count(), 1, "{Text}");
        let Fault: serde_json::Value = serde_json::from_str(&Text).unwrap();
        assert_eq!(Fault["Error"]["Code"], "Argument.Usage");
        assert_eq!(Fault["Error"]["Class"], "Invalid");
        assert_eq!(Fault["Error"]["Params"][Parameter], Named);
        assert!(Fault["Error"]["Message"].as_str().unwrap().contains(Named));
        assert_eq!(Fault["Error"].as_object().unwrap().len(), 4);
    }
}
#[test]
fn TextUsageErrorNamesTheArgumentTheUsageAndTheHelpCommandWithExitTwo() {
    for (Language, Label) in [("en", "Usage"), ("zh-Hans", "用法"), ("la", "Usus")] {
        let Output = Armillary(&["--lang", Language, "Session", "List", "--bogus-option"]);
        assert_eq!(Output.status.code(), Some(2));
        // The answer is on the error stream: nothing reaches a pipe that reads output.
        assert!(Output.stdout.is_empty());
        let Notice = String::from_utf8(Output.stderr).unwrap();
        assert!(Notice.contains("--bogus-option"), "{Notice}");
        assert!(Notice.contains("Argument.Usage"), "{Notice}");
        assert!(
            Notice.contains(&format!("{Label}  armillary session list")),
            "{Notice}"
        );
        assert!(Notice.contains("armillary session list --help"), "{Notice}");
        // The answer is brief and is not root help.
        assert!(Notice.lines().count() <= 6, "{Notice}");
        assert!(!Notice.contains("Principal"), "{Notice}");
        // A pipe receives no style sequence.
        assert!(!Notice.contains('\u{1b}'), "{Notice}");
    }
    // A noun that does not exist is answered with the usage of the program.
    let Output = Armillary(&["--lang", "en", "Sesion", "List"]);
    assert_eq!(Output.status.code(), Some(2));
    let Notice = String::from_utf8(Output.stderr).unwrap();
    assert!(Notice.contains("Sesion") && Notice.contains("armillary --help"));
    assert!(Notice.lines().count() <= 6, "{Notice}");
}
#[test]
fn StreamFaultFrameWithoutACodeIsAProtocolFault() {
    let Named = SseDecoder::default()
        .Push(b"event: Protocol.Error\ndata: {\"Code\":\"Events.ResetRequired\",\"Params\":{}}\n\n")
        .unwrap_err();
    assert_eq!(Named.Code, "Events.ResetRequired");
    let Unnamed = SseDecoder::default()
        .Push(b"event: Protocol.Error\ndata: {\"Params\":{}}\n\n")
        .unwrap_err();
    assert_eq!(Unnamed.Code, "Protocol.Invalid");
}
