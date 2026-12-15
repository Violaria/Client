//! Run the real operator commands with a disposable profile and an external
//! ADB stand-in. Never discover an operator's real USB devices in this suite.
#![cfg(unix)]
#[path = "Support/TestExecutable.rs"]
mod TestExecutable;

use serde_json::{Value, json};
use std::{fs, os::unix::fs::PermissionsExt, path::Path};

fn Invoke(Root: &Path, Action: &str, Value: &str, Expected: bool) -> Value {
    let Output = TestExecutable::Command()
        .current_dir(Root)
        .env("HOME", Root)
        .env("XDG_CONFIG_HOME", Root)
        .env("XDG_STATE_HOME", Root)
        .env("PATH", Root)
        .args(["--json", "phone", Action, Value])
        .output()
        .unwrap();
    let Text = String::from_utf8(Output.stdout).unwrap();
    let Error = String::from_utf8(Output.stderr).unwrap();
    assert_eq!(Output.status.success(), Expected, "{Text} {Error}");
    for Private in ["USB_SERIAL", "0123456789abcdef", "transport_id"] {
        assert!(!Text.contains(Private) && !Error.contains(Private));
    }
    serde_json::from_str(&Text).unwrap()
}

fn Prepare(Root: &Path) -> Value {
    let Adb = Root.join("adb");
    fs::write(
        &Adb,
        r#"#!/bin/sh
echo yes > probed
case "$1" in
devices) printf 'other device transport_id:1\nUSB_SERIAL device transport_id:2\n' ;;
-t) test "$2" = 2 || exit 1
printf '0\n0123456789abcdef\n5d41b1fd-e812-47b4-ae5f-ad515ed72386\n' ;;
*) exit 1 ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&Adb, fs::Permissions::from_mode(0o700)).unwrap();
    json!({"Device":"Node","Name":"Test","Kind":"Usb","Target":"USB_SERIAL",
        "Applications":[{"Package":"org.example.test","Actions":["Observe"]}]})
}

#[test]
fn EnrollmentTargetsOneTransportAndRemovalInvalidatesItsIdentity() {
    let Temp = tempfile::tempdir().unwrap();
    let Root = Temp.path();
    fs::write(Root.join("phone.json"), Prepare(Root).to_string()).unwrap();
    let Profile = || -> Value {
        let Data = fs::read_to_string(Root.join("armillary/phones.json")).unwrap();
        assert!(!Data.contains("0123456789abcdef"));
        serde_json::from_str(&Data).unwrap()
    };
    assert_eq!(
        Invoke(Root, "add", "phone.json", true),
        json!({"Name":"Test","Registered":true})
    );
    let First = Profile()["Phones"][0]["Registration"]
        .as_str()
        .unwrap()
        .to_owned();
    Invoke(Root, "add", "phone.json", false);
    assert_eq!(Profile()["Phones"].as_array().unwrap().len(), 1);
    Invoke(Root, "return", "Test", false);
    for Action in ["Pause", "Takeover", "Return"] {
        let Command = format!("{}", Action.to_lowercase());
        assert_eq!(
            Invoke(Root, &Command, "Test", true),
            json!({"Name":"Test","Operation":Action})
        );
    }
    assert_eq!(Profile()["Phones"][0]["Registration"], First);
    Invoke(Root, "remove", "Test", true);
    assert!(Profile().get("Phones").is_none());
    Invoke(Root, "add", "phone.json", true);
    assert_ne!(Profile()["Phones"][0]["Registration"], First);
}

#[test]
fn WildcardRegistrationFailsBeforeDiscovery() {
    let Temp = tempfile::tempdir().unwrap();
    let Root = Temp.path();
    let mut Config = Prepare(Root);
    Config["Device"] = json!("*");
    fs::write(Root.join("phone.json"), Config.to_string()).unwrap();
    Invoke(Root, "add", "phone.json", false);
    assert!(!Root.join("probed").exists());
}

#[test]
fn AnIsolatedPhoneCannotShareAProfileWithAShellOrControlRealApps() {
    let Temp = tempfile::tempdir().unwrap();
    let Root = Temp.path();
    let mut Config = Prepare(Root);
    Config["Isolated"] = json!(true);
    let File = Root.join("phone.json");
    fs::write(&File, Config.to_string()).unwrap();
    Invoke(Root, "add", "phone.json", false);
    Config["Kind"] = json!("Emulator");
    fs::write(&File, Config.to_string()).unwrap();
    Invoke(Root, "add", "phone.json", false);
    assert!(!Root.join("probed").exists());
    let Fake = Root.join("adb");
    let Script = fs::read_to_string(&Fake)
        .unwrap()
        .replace(r"0\n0123", r"1\n0123");
    fs::write(Fake, Script).unwrap();
    Config["Applications"][0]["Package"] = json!("org.armillary.fixture");
    fs::write(File, Config.to_string()).unwrap();
    let Profile = Root.join("armillary/device.json");
    fs::create_dir_all(Profile.parent().unwrap()).unwrap();
    fs::write(
        &Profile,
        json!({"Id":"fixture","ShellAccess":true}).to_string(),
    )
    .unwrap();
    Invoke(Root, "add", "phone.json", false);
    assert!(
        !fs::read_to_string(&Profile)
            .unwrap()
            .contains("org.armillary.fixture")
    );
    fs::write(
        &Profile,
        json!({"Id":"fixture","ShellAccess":false}).to_string(),
    )
    .unwrap();
    Invoke(Root, "add", "phone.json", true);
}

#[test]
fn UnresolvedMobileEffectsCannotBeRemovedOrReconciledByAnotherId() {
    let Temp = tempfile::tempdir().unwrap();
    let Root = Temp.path();
    fs::write(Root.join("phone.json"), Prepare(Root).to_string()).unwrap();
    Invoke(Root, "add", "phone.json", true);
    let Home = Root.join("armillary");
    let Profile: Value =
        serde_json::from_slice(&fs::read(Home.join("phones.json")).unwrap()).unwrap();
    let Identity = Profile["Phones"][0]["Identity"].as_str().unwrap();
    let Marker = Home.join(format!("phone-{Identity}.pending"));
    let Id = "b".repeat(64);
    fs::write(&Marker, &Id).unwrap();
    Invoke(Root, "remove", "Test", false);
    assert_eq!(Invoke(Root, "review", "Test", true)["CallId"], Id);
    let Reconcile = |Key: &str, Outcome: &str| {
        TestExecutable::Command()
            .current_dir(Root)
            .env("HOME", Root)
            .env("XDG_CONFIG_HOME", Root)
            .env("XDG_STATE_HOME", Root)
            .env("PATH", Root)
            .args(["--json", "phone", "reconcile", "Test", Key, Outcome])
            .output()
            .unwrap()
            .status
            .success()
    };
    assert!(!Reconcile(&"a".repeat(64), "not-applied"));
    assert!(!Reconcile(&Id, "applied"));
    assert!(Marker.exists());
    assert!(Reconcile(&Id, "not-applied"));
    assert!(!Marker.exists());
    assert!(!Reconcile(&Id, "applied"));
}
