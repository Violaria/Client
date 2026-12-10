#[path = "Support/TestExecutable.rs"]
mod TestExecutable;
use ArmillaryCli::{
    Locale, formatDate,
    Transport::{Projection, SseDecoder},
};
use fluent_bundle::FluentArgs;
use serde_json::{Value, json};
#[test]
fn sharedFluentAndNumericFormatVectors() {
    let fixtures: Value =
        serde_json::from_str(include_str!("../../fixtures/locales.json")).unwrap();
    for vector in fixtures["messages"].as_array().unwrap() {
        let locale = Locale::new(vector["language"].as_str().unwrap());
        let mut args = FluentArgs::new();
        for (key, value) in vector["args"].as_object().unwrap() {
            if let Some(number) = value.as_u64() {
                args.set(key, number);
            } else {
                args.set(key, value.as_str().unwrap());
            }
        }
        assert_eq!(
            locale
                .format(vector["key"].as_str().unwrap(), &args)
                .unwrap(),
            vector["text"].as_str().unwrap()
        );
    }
    for vector in fixtures["dates"].as_array().unwrap() {
        assert_eq!(
            formatDate(vector["input"].as_str().unwrap()).unwrap(),
            vector["text"].as_str().unwrap()
        );
    }
    assert!(
        Locale::new("la")
            .format("missing", &FluentArgs::new())
            .is_err()
    );
    assert!(
        Locale::new("la")
            .format("runEnded", &FluentArgs::new())
            .is_err()
    );
}
#[test]
fn sharedProjectionContracts() {
    let fixtures: Value = serde_json::from_str(include_str!("../../fixtures/events.json")).unwrap();
    for fixture in fixtures.as_array().unwrap() {
        let mut projection = Projection {
            session: "s".into(),
            cursor: fixture["cursor"].as_str().unwrap().parse().unwrap(),
        };
        let event=serde_json::from_value(json!({"protocolVersion":"2.0","sessionId":"s","sequence":fixture["sequence"],"eventId":format!("s:{}",fixture["sequence"].as_str().unwrap()),"type":fixture["type"],"payload":{},"future":true})).unwrap();
        match fixture["result"].as_str().unwrap() {
            "error" => assert!(projection.accept(&event).is_err()),
            "duplicate" => assert!(!projection.accept(&event).unwrap()),
            _ => assert!(projection.accept(&event).unwrap()),
        }
    }
}
#[test]
fn fragmentedUtf8EventsAndTruncatedFrames() {
    let event = json!({"protocolVersion":"2.0","sessionId":"s","sequence":"1","eventId":"s:1","type":"model.text","payload":{"text":"你好 ☾"}});
    let frame = format!("id: s:1\nevent: armillary\ndata: {event}\n\n");
    let mut decoder = SseDecoder::default();
    let mut events = Vec::new();
    for byte in frame.as_bytes() {
        events.extend(decoder.push(&[*byte]).unwrap());
    }
    assert_eq!(events.len(), 1);
    assert_eq!(serde_json::to_value(&events[0]).unwrap(), event);
    let mut truncated = SseDecoder::default();
    assert!(
        truncated
            .push(&frame.as_bytes()[..frame.len() - 2])
            .unwrap()
            .is_empty()
    );
    assert!(SseDecoder::default().push(&[255, 10]).is_err());
}
#[test]
fn cliHelpIsLocalizedAndMachineIdentityIsStable() {
    for (language, label) in [("en", "Usage"), ("zh-Hans", "用法"), ("la", "Usus")] {
        let output = std::process::Command::new(TestExecutable::Cli())
            .args(["--lang", language, "--help"])
            .output()
            .unwrap();
        assert!(output.status.success());
        let help = String::from_utf8(output.stdout).unwrap();
        assert!(help.contains(label));
        assert!(help.contains("Armillary CLI"));
        assert!(!help.contains("浑仪"));
        assert!(!help.contains("[default:"));
        if language != "en" {
            assert!(!help.contains("Usage:"));
            assert!(!help.contains("Options:"));
        }
    }
    assert_eq!(unicode_width::UnicodeWidthStr::width("会话"), 4);
}

/// Runs the binary with its settings in an empty directory.
fn armillary(arguments: &[&str]) -> std::process::Output {
    let settings = tempfile::tempdir().unwrap();
    std::process::Command::new(TestExecutable::Cli())
        .args(arguments)
        .env("XDG_CONFIG_HOME", settings.path())
        .env("XDG_STATE_HOME", settings.path())
        .output()
        .unwrap()
}
#[test]
fn jsonUsageErrorIsOneFaultOnStandardOutputWithExitTwo() {
    for (arguments, parameter, named) in [
        (
            vec!["--json", "session", "list", "--bogusOption"],
            "argument",
            "--bogusOption",
        ),
        (
            vec!["session", "list", "--token-file", "t", "--json"],
            "argument",
            "--token-file",
        ),
        (vec!["--json", "sessions"], "command", "sessions"),
        (
            vec!["--json", "approval", "decide", "a", "maybe"],
            "value",
            "maybe",
        ),
    ] {
        let output = armillary(&arguments);
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        assert!(output.stderr.is_empty(), "{arguments:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert_eq!(text.lines().count(), 1, "{text}");
        let fault: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(fault["error"]["code"], "argument.usage");
        assert_eq!(fault["error"]["class"], "invalid");
        assert_eq!(fault["error"]["params"][parameter], named);
        assert!(fault["error"]["message"].as_str().unwrap().contains(named));
        assert_eq!(fault["error"].as_object().unwrap().len(), 4);
    }
}
#[test]
fn textUsageErrorNamesTheArgumentTheUsageAndTheHelpCommandWithExitTwo() {
    for (language, label) in [("en", "Usage"), ("zh-Hans", "用法"), ("la", "Usus")] {
        let output = armillary(&["--lang", language, "session", "list", "--bogusOption"]);
        assert_eq!(output.status.code(), Some(2));
        // The answer is on the error stream: nothing reaches a pipe that reads output.
        assert!(output.stdout.is_empty());
        let notice = String::from_utf8(output.stderr).unwrap();
        assert!(notice.contains("--bogusOption"), "{notice}");
        assert!(notice.contains("argument.usage"), "{notice}");
        assert!(
            notice.contains(&format!("{label}  armillary session list")),
            "{notice}"
        );
        assert!(notice.contains("armillary session list --help"), "{notice}");
        // The answer is brief and is not root help.
        assert!(notice.lines().count() <= 6, "{notice}");
        assert!(!notice.contains("principal"), "{notice}");
        // A pipe receives no style sequence.
        assert!(!notice.contains('\u{1b}'), "{notice}");
    }
    // A noun that does not exist is answered with the usage of the program.
    let output = armillary(&["--lang", "en", "sesion", "list"]);
    assert_eq!(output.status.code(), Some(2));
    let notice = String::from_utf8(output.stderr).unwrap();
    assert!(notice.contains("sesion") && notice.contains("armillary --help"));
    assert!(notice.lines().count() <= 6, "{notice}");
}
#[test]
fn streamFaultFrameWithoutACodeIsAProtocolFault() {
    let named = SseDecoder::default()
        .push(b"event: protocol.error\ndata: {\"code\":\"events.resetRequired\",\"params\":{}}\n\n")
        .unwrap_err();
    assert_eq!(named.code, "events.resetRequired");
    let unnamed = SseDecoder::default()
        .push(b"event: protocol.error\ndata: {\"params\":{}}\n\n")
        .unwrap_err();
    assert_eq!(unnamed.code, "protocol.invalid");
}
