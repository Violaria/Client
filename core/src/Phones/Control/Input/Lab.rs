//! Explicitly opt-in, isolated test application only. See android/README.md.
//! Exercise real frame decoding and the instrumented bridge without adding
//! a device, recipe or permission to any production Host.
use super::*;
use crate::Screens::Discovery;

#[tokio::test]
#[ignore = "requires the isolated motion application and a private video feed"]
async fn ScreenRoundTrip() {
    RoundTrip(None, false).await
}

/// The caller must hold the device lock and supply both locally built APK
/// digests. This test never accepts a package, component, or gesture from
/// the environment and never writes an enrollment.
#[tokio::test]
#[ignore = "requires a dedicated physical receiver with the isolated fixture"]
async fn ReceiverRoundTrip() {
    let Target = std::env::var("ARMILLARY_LAB_RECEIVER").unwrap();
    assert!(!Target.is_empty());
    RoundTrip(Some(Target), true).await;
}

#[tokio::test]
#[ignore = "requires a physical phone running the isolated motion application"]
async fn FullScreenRoundTrip() {
    let Target = std::env::var("ARMILLARY_LAB_RECEIVER").unwrap();
    assert!(!Target.is_empty());
    RoundTrip(Some(Target), false).await;
}
async fn RoundTrip(Receiver: Option<String>, External: bool) {
    let Physical = Receiver.is_some();
    const App: &str = "org.armillary.motion";
    const Activity: &str = "org.armillary.motion.Targets";
    const Component: &str = "org.armillary.controls/.Bridge";
    let Transport = CheckTransport(Physical).await;
    let Socket = std::env::var("ARMILLARY_LAB_FEED").unwrap();
    let Home = tempfile::tempdir().unwrap();
    let Base = Paths(Home.path(), "isolated");
    // Keep the system keyboard toolbar outside the test app crop.
    let (Top, Bottom) = if Physical { (300, 700) } else { (150, 850) };
    let Display = if Physical && !External {
        json!({"Socket":Socket})
    } else {
        json!({"Socket":Socket,"Areas":[{"Activity":Activity,"Top":Top,"Bottom":Bottom,"Left":50,"Right":950}]})
    };
    let Policy: Controls::Controls =
        serde_json::from_value(json!({"Activity":Activity,"Elements":[],"Display":Display}))
            .unwrap();
    let mut Request = super::super::Tests::Request();
    Request.Package = App.into();
    Request.PhoneId = "c".repeat(64);
    let (Target, Kind, ApplicationSha, BridgeSha) = match &Receiver {
        Some(T) => (
            T.as_str(),
            "Usb",
            std::env::var("ARMILLARY_LAB_APPLICATION_SHA").unwrap(),
            std::env::var("ARMILLARY_LAB_BRIDGE_SHA").unwrap(),
        ),
        None => ("isolated", "Emulator", "a".repeat(64), "b".repeat(64)),
    };
    let mut B:Binding=serde_json::from_value(json!({"Registration":Request.Registration,"Identity":"fixture","Configuration":{
        "Device":"lab","Name":"Lab","Target":Target,"Isolated":true,"Kind":Kind,
        "Applications":[{"Package":App,"Actions":["Observe","Tap","Swipe","Input"]}],
        "Adapter":{"ApplicationSha256":ApplicationSha,"BridgeSha256":BridgeSha,"Controls":Policy}}})).unwrap();
    if !Physical {
        B.Configuration.Applications[0]
            .Actions
            .push(PhoneAction::Launch);
    }
    if Physical {
        let Listing = Adb(&["devices", "-l"]).await.unwrap();
        let Observed = super::super::super::Probe(&Listing, &B.Configuration)
            .await
            .unwrap();
        assert!(
            Observed
                .Transport
                .rsplit_once('/')
                .is_some_and(|(_, Id)| Id == Transport)
        );
        let Adapter = B.Configuration.Adapter.as_ref().unwrap().For(App).unwrap();
        Adapter
            .Verify(&Transport, App, &mut Default::default())
            .await
            .unwrap();
    }
    let Driver = if External {
        Accessory::Factory.Id()
    } else {
        Android::Bridge.Id()
    };
    B.Configuration.InputDriver = serde_json::from_value(json!(Driver)).unwrap();
    assert!(B.Configuration.InputDriver.Allows(Driver));
    let Part = |Driver: &str| json!({"Driver":Driver,"Endpoint":B.Registration,"Settings":{}});
    let mut Input = Part(Driver);
    Input["Settings"] = json!({"ClickRadius":"12","MaximumOffset":"12"});
    let Extras = Extras(Physical, External, &Part);
    Request.Screen = Some(
        serde_json::from_value(
            json!({"TargetId":Request.PhoneId,"Revision":1,"BindingRevision":1,"Name":"Lab",
        "Source":Part(Picture::Picture.Id()),"Input":Input,"Extras":Extras}),
        )
        .unwrap(),
    );
    let Issued = "a".repeat(64);
    let Guard = Interrupt::Guard {
        Channel: Default::default(),
        CallId: &Issued,
        Base: &Base,
        Registration: &B.Registration,
        Policy: Some(&Policy),
    };
    let mut Held = Claim(&Base, &Request).unwrap();
    Held.Screen = Connected::Open(
        &B,
        &Request,
        &Held.Permit,
        &Base,
        &Transport,
        &Runs::default(),
    )
    .await
    .unwrap();
    let Endpoint = || Endpoint {
        Transport: &Transport,
        Component,
        Guard: &Guard,
    };
    let Start = std::time::Instant::now();
    if External {
        tokio::time::sleep(Duration::from_millis(900)).await;
    }
    let mut Log = std::io::stderr();
    if !Physical {
        CheckLaunch(&mut Held, &mut Request, Endpoint(), &mut Log).await;
        Held.Permit.Until = Instant::now() + LeaseTime;
    }
    let Labels = if External {
        vec!["B", "B", "B", "B", "B", "B", "Draft"]
    } else {
        vec!["B", "B", "B", "B", "Draft", "B"]
    };
    for (I, Label) in Labels.into_iter().enumerate() {
        assert!(Held.Permit.Valid());
        // Wait for the operating system clipboard preview to leave the crop.
        if I == 5 && !External {
            WaitForClipboard(&Transport).await;
        }
        if External && I == 1 {
            tokio::time::sleep(Duration::from_millis(900)).await;
        }
        let Read:PhoneOperation=serde_json::from_value(json!({"Action":"Observe","PhoneId":Request.PhoneId,
            "Package":App,"ConnectionId":Request.ConnectionId,"Generation":Held.Permit.Generation,"Locate":Label})).unwrap();
        let Frame = Visual::Read(&Transport, Component, &Read, &mut Held, &Guard)
            .await
            .unwrap();
        assert!(Frame["Frame"].as_str().is_some_and(|F| F.len() > 1024));
        if External && I == 0 {
            CheckCalibration(&Base, &mut Log);
        }
        let Point = &Frame["ControlPoint"];
        assert!(Point.is_object());
        assert!(Held.Screen.Provider(Method::Clipboard).is_some());
        let (Action, Gesture) = match I {
            4 | 5 if External => (
                "Swipe",
                json!({"Point":{"X":420,"Y":710},"End":{"X":580,"Y":710}}),
            ),
            6 if External => ("Input", json!({"Point":Point,"Text":"1234"})),
            4 => (
                "Input",
                json!({"Point":Point,"Text":"hello 世界 こんにちは 🌱"}),
            ),
            5 => (
                "Swipe",
                json!({"Point":{"X":420,"Y":620},"End":{"X":580,"Y":620}}),
            ),
            _ => ("Tap", json!({"Point":Point})),
        };
        let Op:PhoneOperation=serde_json::from_value(json!({"Action":Action,"PhoneId":Read.PhoneId,"Package":App,
            "ConnectionId":Read.ConnectionId,"Generation":Read.Generation,"ObservationId":Frame["Observation"]["ObservationId"],"Gesture":Gesture})).unwrap();
        if I == 0 {
            let mut Invalid = Op.clone();
            Invalid.Gesture.as_mut().unwrap().Point.X += 1;
            assert!(Visual::Target(&Invalid, Held.Page.as_ref().unwrap(), Some(&Policy)).is_err());
        }
        let Step = TestStep(&Op, Held.Screen.Frame.as_ref().unwrap(), External, I);
        let Write = match &Step {
            Some(S) => Write::Step(&Request.Package, S),
            None => Write::Legacy(&Op),
        };
        let Pending = Pending::Begin(&Base, &Issued).unwrap();
        let Delivery = Held
            .Screen
            .Prepare(Endpoint(), Write, Held.Page.as_ref())
            .unwrap()
            .await;
        assert!(Guard.InFlight());
        Pending.Finish().unwrap();
        assert!(
            matches!(Delivery, Delivery::Verified),
            "step {I} lacks confirmation {Delivery:?}"
        );
        assert!(
            Held.Screen
                .Prepare(Endpoint(), Write, Held.Page.as_ref())
                .is_err()
        );
        use std::io::Write as _;
        if External && I == 5 {
            writeln!(Log, "two contacts verified").unwrap();
        }
        writeln!(
            Log,
            "frame {} {} verified, replay refused, elapsed {} ms",
            I + 1,
            Step.as_ref().map_or_else(
                || Action.to_owned(),
                |S| json!(S.Action)["Kind"].as_str().unwrap().to_owned()
            ),
            Start.elapsed().as_millis()
        )
        .unwrap();
        Held.Permit.Until = Instant::now() + LeaseTime;
    }
    drop(Held);
    if External {
        Restored(Base).await;
    }
}
async fn CheckLaunch(
    Held: &mut Lease,
    Request: &mut PhoneDispatch,
    Link: Endpoint<'_>,
    Log: &mut impl std::io::Write,
) {
    let Read: PhoneOperation = serde_json::from_value(json!({
        "Action":"Observe","Screen":true,"PhoneId":Request.PhoneId,"Package":Request.Package,
        "ConnectionId":Request.ConnectionId,"Generation":Held.Permit.Generation
    }))
    .unwrap();
    Visual::Read(Link.Transport, Link.Component, &Read, Held, Link.Guard)
        .await
        .unwrap();
    let Step = ArmillaryKernel::Screen::Decode(&json!({
        "Version":"1","TargetId":Read.PhoneId,"ConnectionId":Read.ConnectionId,
        "Generation":Read.Generation,"Frame":Held.Screen.Frame,
        "Action":{"Kind":"Open","Application":Request.Package}
    }))
    .unwrap();
    Request.Action = PhoneAction::Launch;
    Request.Generation = Some(Read.Generation);
    Request.Step = Some(Step.clone());
    assert!(Payload(Request).unwrap().is_none());
    Held.Screen.Admit(&Request.Action, None).unwrap();
    let Pending = Pending::Begin(Link.Guard.Base, Link.Guard.CallId).unwrap();
    let Result = Held
        .Screen
        .Prepare(
            Link,
            Write::Step(&Request.Package, &Step),
            Held.Page.as_ref(),
        )
        .unwrap()
        .await;
    Pending.Finish().unwrap();
    assert!(
        matches!(Result, Delivery::Verified),
        "Open not confirmed: {Result:?}"
    );
    assert!(
        Held.Screen
            .Prepare(
                Link,
                Write::Step(&Request.Package, &Step),
                Held.Page.as_ref()
            )
            .is_err()
    );
    writeln!(Log, "Open verified, replay refused").unwrap();
}

async fn Restored(Base: PathBuf) {
    for _ in 0..80 {
        if Lock(&Base, "lock").is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(Lock(&Base, "lock").is_ok());
    assert!(!crate::Interaction::Interrupted(&Base));
}

fn CheckCalibration(Base: &Path, Log: &mut impl std::io::Write) {
    let Evidence: Value =
        serde_json::from_slice(&std::fs::read(Base.with_extension("calibration")).unwrap())
            .unwrap();
    assert_eq!(Evidence["Passed"], true);

    writeln!(
        Log,
        "Five-point errors {} px, limit {}",
        Evidence["Errors"], Evidence["Limit"]
    )
    .unwrap();
}

async fn WaitForClipboard(Transport: &str) {
    let Began = Instant::now();
    tokio::time::sleep(Duration::from_secs(5)).await;
    loop {
        let Overlay = Adb(&[
            "-t",
            Transport,
            "shell",
            "dumpsys window windows | grep -i 'Window #.*Clipboard' | wc -l",
        ])
        .await
        .unwrap();
        if Overlay.trim() == "0" {
            break;
        }
        assert!(
            Began.elapsed() < Duration::from_secs(15),
            "clipboard preview still present"
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

fn TestStep(
    Op: &PhoneOperation,
    F: &ArmillaryProtocol::ScreenFrame,
    External: bool,
    I: usize,
) -> Option<ScreenStep> {
    // Keep one original tap to exercise the compatibility boundary on the same lease.
    if I == 0 {
        return None;
    }
    let Gesture = Op.Gesture.as_ref().unwrap();
    let Pixels = |P| ArmillaryKernel::Screen::Pixels(P, F);
    let Point = Pixels(&Gesture.Point);
    let Action = match I {
        1 => json!({"Kind":"LongPress","Point":Point,"DurationMs":730}),
        5 if External => {
            let At = |X: u64| json!({"X":(F.Width-1)*X/1000,"Y":(F.Height-1)*710/1000});
            json!({"Kind":"Touch","Contacts":[
                {"Start":At(440),"End":At(400)},{"Start":At(560),"End":At(600)}
            ],"DurationMs":350})
        }
        _ if Gesture.Text.is_some() => json!({"Kind":"Type","Text":Gesture.Text}),
        _ if Gesture.End.is_some() => {
            json!({"Kind":"Drag","Point":Point,"End":Pixels(Gesture.End.as_ref().unwrap()),"Button":"Left","DurationMs":350})
        }
        _ => json!({"Kind":"Click","Point":Point,"Button":"Left"}),
    };
    Some(ArmillaryKernel::Screen::Decode(&json!({"Version":"1","TargetId":Op.PhoneId,
                "ConnectionId":Op.ConnectionId,"Generation":Op.Generation,"Frame":F,"Action":Action})).unwrap())
}

async fn CheckTransport(Physical: bool) -> String {
    let Transport = std::env::var("ARMILLARY_LAB_TRANSPORT").unwrap();
    assert!(Transport.bytes().all(|B| B.is_ascii_digit()));
    let Shell = async |Arg: &str| Adb(&["-t", &Transport, "shell", Arg]).await.unwrap();
    if !Physical {
        assert_eq!(Shell("getprop ro.kernel.qemu").await.trim(), "1");
    }
    assert!(
        Shell("dumpsys window displays | grep mCurrentFocus")
            .await
            .lines()
            .any(|L| L.contains("mCurrentFocus=Window{")
                && L.contains(" u0 org.armillary.motion/org.armillary.motion.Targets}"))
    );
    Transport
}

fn Extras(Physical: bool, External: bool, Part: &impl Fn(&str) -> Value) -> Vec<Value> {
    let mut Extras = vec![Part(Picture::Tree.Id()), Part(Paste::Paste.Id())];
    if !Physical {
        Extras.push(Part(Launcher::Launcher.Id()));
    }
    if External && std::env::var_os("ARMILLARY_LAB_OPERATOR_TOUCH").is_some() {
        Extras.push(Part(Touch::Sensor.Id()));
    }
    Extras
}
