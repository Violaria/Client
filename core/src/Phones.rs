//! Local Android enrollment. Targets stay on the connector. The
//! Host receives a per-enrollment nonce, never a serial or an Android ID.
mod Adapter;
mod Control;
mod Controls;
mod Discovery;
use crate::{
    Profile::StateHome,
    Project::FolderWorkspace::{self, Ledger},
    Registry::{Operation, PathValue::Identifier},
    Transport::{Client, Failure, Result},
};
use ArmillaryProtocol::{DeviceReply, ValidateDocument};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::Digest;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
mod Connector;
#[cfg(unix)]
pub use Connector::Serve;
pub use Connector::ServeStream;
#[cfg(not(unix))]
pub async fn Serve(_: &str, _: &Path) -> Result<()> {
    Err(Offline())
}

use ArmillaryProtocol::{
    LimitPhoneProbeBytes, LimitPhoneProbeSeconds, LimitPhonesPerDevice, PhoneApplication,
    PhoneKind, PhoneReport, PhoneState,
};

pub use Control::{Decision, Handoff, Reconcile, Review, Transfer};

use std::{collections::BTreeSet, process::Stdio};
use tokio::io::AsyncReadExt;
use uuid::Uuid;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Binding {
    Registration: String,
    Identity: String,
    Configuration: Configuration,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Configuration {
    #[serde(default, skip_serializing_if = "Control::Input::Selection::Implicit")]
    InputDriver: Control::Input::Selection,
    Device: String,
    Name: String,
    Target: String,
    #[serde(default)]
    Isolated: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    Shared: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    Adapter: Option<Adapter::Policies>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    RemoteHandoff: Option<bool>,
    Kind: PhoneKind,
    Applications: Vec<PhoneApplication>,
}

impl Configuration {
    fn Controlled(&self) -> bool {
        self.Isolated || self.Shared
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    Phones: Vec<Binding>,
}

fn FileError(Error: impl std::fmt::Display) -> Failure {
    Failure::New("File.State", Error.to_string())
}

fn Read(State: &Path) -> Result<Profile> {
    match std::fs::read(State.join("phones.json")) {
        Ok(Data) => serde_json::from_slice(&Data).map_err(FileError),
        Err(Error) if Error.kind() == std::io::ErrorKind::NotFound => Ok(Profile::default()),
        Err(Error) => Err(FileError(Error)),
    }
}

// Share the local policy lock only. A process with generic shell access
// must never bypass an enrolled terminal's control barrier.
pub(crate) fn CheckIsolation(State: &Path, Legacy: &[Binding], Generic: bool) -> Result<()> {
    if Generic
        && Legacy
            .iter()
            .chain(&Read(State)?.Phones)
            .any(|B| B.Configuration.Controlled())
    {
        return Err(Invalid());
    }
    Ok(())
}
fn WithProfile<T>(State: &Path, Operation: impl FnOnce(&mut Profile) -> (T, bool)) -> Result<T> {
    std::fs::create_dir_all(State).map_err(FileError)?;
    let Guard = std::fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(State.join("DeviceProfile.lock"))
        .map_err(FileError)?;
    Guard.lock().map_err(FileError)?;
    let mut Profile = Read(State)?;
    let (Output, Changed) = Operation(&mut Profile);
    if Profile.Phones.iter().any(|B| B.Configuration.Controlled()) {
        crate::Device::CheckLocalAccess(State)?;
    }
    if Changed {
        crate::Durable::ReplaceFile(
            &State.join("phones.json"),
            &serde_json::to_vec_pretty(&Profile).map_err(FileError)?,
        )
        .map_err(FileError)?;
    }
    Ok(Output)
}
fn Invalid() -> Failure {
    Failure::New("Phone.Invalid", "Invalid Android enrollment")
}
fn Offline() -> Failure {
    Failure::New("Phone.Offline", "Android transport unavailable")
}
fn Duplicate() -> Failure {
    Failure::New("Phone.Duplicate", "Phone already registered")
}

impl Binding {
    fn Trust(&self) -> String {
        let C = &self.Configuration;
        let mut Fields = vec![
            json!(self.Registration),
            json!(C.Adapter),
            json!(C.Applications),
            if C.Shared {
                json!("Shared")
            } else {
                json!(C.Isolated)
            },
            json!(C.RemoteHandoff),
        ];
        if !C.InputDriver.Implicit() {
            Fields.push(json!({"InputDriver":C.InputDriver}));
        }
        hex::encode(sha2::Sha256::digest(
            serde_json::Value::Array(Fields).to_string(),
        ))
    }

    fn Report(&self, State: PhoneState, ConnectionId: Option<String>) -> PhoneReport {
        PhoneReport {
            Trust: Some(self.Trust()),
            RemoteHandoff: self.Configuration.RemoteHandoff,
            Registration: self.Registration.clone(),
            Name: self.Configuration.Name.clone(),
            Kind: self.Configuration.Kind.clone(),
            State,
            ConnectionId,
            Applications: self.Configuration.Applications.clone(),
        }
    }

    fn Check(&self) -> Result<()> {
        let Target = &self.Configuration.Target;
        let mut Packages = BTreeSet::new();
        let C = &self.Configuration;
        if C.Shared && (C.Isolated || C.Adapter.is_none()) {
            return Err(Invalid());
        }
        if C.RemoteHandoff == Some(true) && !C.Controlled() {
            return Err(Invalid());
        }
        if let Some(Adapter) = &self.Configuration.Adapter {
            Adapter.Check(&self.Configuration)?;
        } else if self.Configuration.Isolated
            && (self.Configuration.Kind != PhoneKind::Emulator
                || self
                    .Configuration
                    .Applications
                    .iter()
                    .any(|App| App.Package != Control::Lab))
        {
            return Err(Invalid());
        }
        if self.Configuration.Device.is_empty()
            || self.Configuration.Device.len() > 64
            || !self
                .Configuration
                .Device
                .bytes()
                .all(|Byte| Byte.is_ascii_alphanumeric() || b"_-".contains(&Byte))
            || Target.is_empty()
            || Target.len() > 256
            || !Target
                .bytes()
                .all(|Byte| Byte.is_ascii_alphanumeric() || b".:_-".contains(&Byte))
            || self.Configuration.Name.trim().is_empty()
            || self
                .Configuration
                .Applications
                .iter()
                .any(|App| !Packages.insert(&App.Package))
        {
            return Err(Invalid());
        }
        ValidateDocument(
            "PhoneReport",
            &json!(self.Report(PhoneState::Offline, None)),
        )
        .map_err(|_| Invalid())
    }
}

/// Both streams and lifetime are bounded even when the adb daemon hangs.
async fn Adb(Arguments: &[&str]) -> Result<String> {
    let Work = async {
        let mut Child = tokio::process::Command::new("adb")
            .args(Arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| Offline())?;
        let mut Bytes = Vec::new();
        Child
            .stdout
            .take()
            .ok_or_else(Offline)?
            .take(LimitPhoneProbeBytes + 1)
            .read_to_end(&mut Bytes)
            .await
            .map_err(|_| Offline())?;
        if Bytes.len() > LimitPhoneProbeBytes as usize
            || !Child.wait().await.map_err(|_| Offline())?.success()
        {
            return Err(Offline());
        }
        String::from_utf8(Bytes).map_err(|_| Invalid())
    };
    tokio::time::timeout(Duration::from_secs(LimitPhoneProbeSeconds), Work)
        .await
        .map_err(|_| Offline())?
}

fn Transport<'a>(Listing: &'a str, Target: &str) -> std::result::Result<&'a str, PhoneState> {
    let mut Found = Listing
        .lines()
        .map(str::split_whitespace)
        .filter(|Fields| Fields.clone().next() == Some(Target));
    let mut Fields = Found.next().ok_or(PhoneState::Offline)?;
    if Found.next().is_some() {
        return Err(PhoneState::Mismatch);
    }
    match Fields.nth(1) {
        Some("device") => {}
        Some("unauthorized") => return Err(PhoneState::Unauthorized),
        _ => return Err(PhoneState::Offline),
    }
    Fields
        .find_map(|Field| Field.strip_prefix("transport_id:"))
        .filter(|Id| Id.parse::<u64>().is_ok_and(|Value| Value > 0))
        .ok_or(PhoneState::Mismatch)
}

struct Observed {
    Identity: String,
    Transport: String,
}

async fn Probe(Listing: &str, Config: &Configuration) -> std::result::Result<Observed, PhoneState> {
    let (Kind, Observed) = Identify(Listing, &Config.Target).await?;
    if Kind != Config.Kind {
        return Err(PhoneState::Mismatch);
    }
    Ok(Observed)
}

async fn Identify(
    Listing: &str,
    Target: &str,
) -> std::result::Result<(PhoneKind, Observed), PhoneState> {
    let Id = Transport(Listing, Target)?;
    // A single fixed query is pinned to the selected transport, even if a
    // phone with the same serial reconnects during discovery.
    const Query: &str = "getprop ro.kernel.qemu; settings get secure android_id; cat /proc/sys/kernel/random/boot_id";
    let Response = Adb(&["-t", Id, "shell", Query])
        .await
        .map_err(|_| PhoneState::Offline)?;
    let mut Lines = Response.lines();
    let Kind = match Lines.next() {
        Some("1") => PhoneKind::Emulator,
        Some("" | "0") if !Target.contains(':') && !Target.starts_with("emulator-") => {
            PhoneKind::Usb
        }
        _ => return Err(PhoneState::Mismatch),
    };
    let Android = Lines
        .next()
        .filter(|Text| Text.len() == 16 && Text.bytes().all(|B| B.is_ascii_hexdigit()))
        .ok_or(PhoneState::Mismatch)?;
    let Boot = Lines
        .next()
        .and_then(|Text| Uuid::parse_str(Text).ok())
        .ok_or(PhoneState::Mismatch)?;
    if Lines.next().is_some() {
        return Err(PhoneState::Mismatch);
    }
    let Identity = format!("{:x}", sha2::Sha256::digest(Android.as_bytes()));
    Ok((
        Kind,
        Observed {
            Identity,
            Transport: format!("{Boot}/{Id}"),
        },
    ))
}

/// A stream reconnect or a failed probe invalidates all references to the
/// previous connection, even if adb later reuses the same transport number.
#[derive(Default)]
pub(super) struct Connections {
    Links: Mutex<HashMap<String, Link>>,
    Discovery: Discovery::Offers,
    pub(super) Changed: tokio::sync::Notify,
}

#[derive(Clone)]
struct Link {
    Trust: Option<String>,
    Transport: String,
    Id: String,
    Slot: Control::Slot,
}

impl Connections {
    fn Refresh(&self, Observations: Vec<(PhoneReport, Option<String>)>) -> Vec<PhoneReport> {
        let mut Previous = crate::DeviceStateLock(&self.Links);
        let mut Next = HashMap::new();
        let Reports = Observations
            .into_iter()
            .map(|(mut Report, Transport)| {
                if let Some(Transport) = Transport {
                    let Link = Previous
                        .remove(&Report.Registration)
                        .filter(|Prior| Prior.Transport == Transport && Prior.Trust == Report.Trust)
                        .unwrap_or_else(|| Link {
                            Trust: Report.Trust.clone(),
                            Transport,
                            Id: Uuid::new_v4().to_string(),
                            Slot: Default::default(),
                        });
                    Report.ConnectionId = Some(Link.Id.clone());
                    Next.insert(Report.Registration.clone(), Link);
                }
                Report
            })
            .collect();
        *Previous = Next;
        Reports
    }
}

pub(super) fn ForNode(Entries: &[Binding], Node: Option<&str>) -> Vec<Binding> {
    Entries
        .iter()
        .filter(|Entry| Some(Entry.Configuration.Device.as_str()) == Node)
        .cloned()
        .collect()
}

pub(super) async fn Reports(
    State: &Path,
    Bindings: Vec<Binding>,
    Tracker: &Connections,
) -> Result<Option<Vec<PhoneReport>>> {
    if Bindings.is_empty() {
        Tracker.Refresh(Vec::new());
        return Ok(None);
    }
    if Bindings.len() > LimitPhonesPerDevice as usize {
        return Err(Invalid());
    }
    let mut Targets = BTreeSet::new();
    let mut Identities = BTreeSet::new();
    for Binding in &Bindings {
        Binding.Check()?;
        if !Targets.insert(&Binding.Configuration.Target) || !Identities.insert(&Binding.Identity) {
            return Err(Duplicate());
        }
    }
    let Listing = Adb(&["devices", "-l"]).await;
    let Reports = futures_util::future::join_all(Bindings.iter().map(|Entry| async {
        let Ok(Text) = &Listing else {
            return (Entry.Report(PhoneState::Offline, None), None);
        };
        match Probe(Text, &Entry.Configuration).await {
            Ok(Found) if Found.Identity == Entry.Identity => {
                let Base = Control::Paths(State, &Entry.Identity);
                match Control::Connection(&Base, &Found.Transport) {
                    Ok(Key) => (Entry.Report(Control::Status(&Base), None), Some(Key)),
                    Err(_) => (Entry.Report(PhoneState::Offline, None), None),
                }
            }
            Ok(_) => (Entry.Report(PhoneState::Mismatch, None), None),
            Err(State) => (Entry.Report(State, None), None),
        }
    }))
    .await;
    Ok(Some(Tracker.Refresh(Reports)))
}

pub async fn Register(File: &Path) -> Result<String> {
    let mut Bytes = Vec::new();
    tokio::fs::File::open(File)
        .await
        .map_err(|_| Invalid())?
        .take(LimitPhoneProbeBytes + 1)
        .read_to_end(&mut Bytes)
        .await
        .map_err(|_| Invalid())?;
    if Bytes.len() > LimitPhoneProbeBytes as usize {
        return Err(Invalid());
    }
    let mut Binding = Binding {
        Configuration: serde_json::from_slice(&Bytes).map_err(|_| Invalid())?,
        Registration: Uuid::new_v4().to_string(),
        Identity: String::new(),
    };
    Binding.Check()?;
    let Found = Probe(&Adb(&["devices", "-l"]).await?, &Binding.Configuration)
        .await
        .map_err(|State| Failure::New("Phone.Offline", format!("Android target: {State:?}")))?;
    if let Some(Adapter) = &Binding.Configuration.Adapter {
        let (_, Transport) = Found.Transport.rsplit_once('/').ok_or_else(Invalid)?;
        for App in &Binding.Configuration.Applications {
            Adapter
                .For(&App.Package)?
                .Verify(Transport, &App.Package)
                .await?;
        }
    }
    Binding.Identity = Found.Identity;
    Save(StateHome()?, Binding, None).await
}

async fn Save(State: PathBuf, Binding: Binding, Deadline: Option<u64>) -> Result<String> {
    tokio::task::spawn_blocking(move || {
        WithProfile(&State, |Record| {
            if Deadline.is_some_and(|D| D <= chrono::Utc::now().timestamp_millis() as u64) {
                return (Err(Invalid()), false);
            }
            let Name = Binding.Configuration.Name.clone();
            if Record.Phones.len() >= LimitPhonesPerDevice as usize {
                return (Err(Invalid()), false);
            }
            if Record.Phones.iter().any(|Old| {
                Old.Configuration.Name == Name
                    || Old.Configuration.Target == Binding.Configuration.Target
                    || Old.Identity == Binding.Identity
            }) {
                return (Err(Duplicate()), false);
            }
            Record.Phones.push(Binding);
            (Ok(Name), true)
        })
    })
    .await
    .map_err(FileError)??
}

pub fn Remove(Name: &str) -> Result<()> {
    let State = StateHome()?;
    WithProfile(&State, |Record| {
        let Some(Index) = Record
            .Phones
            .iter()
            .position(|Entry| Entry.Configuration.Name == Name)
        else {
            return (Err(Invalid()), false);
        };
        let Base = Control::Paths(&State, &Record.Phones[Index].Identity);
        let Ok(_Operator) = crate::Interaction::Lock(&Base, "operator") else {
            return (Err(Invalid()), false);
        };
        let Ok(_Idle) = crate::Interaction::Lock(&Base, "lock") else {
            return (Err(Invalid()), false);
        };
        if crate::Interaction::CheckStop(&Base).is_err() {
            return (Err(Invalid()), false);
        }
        Record.Phones.remove(Index);
        (Ok(()), true)
    })?
}

pub async fn PhoneList(Client: &Client) -> Result<ArmillaryProtocol::PhoneDirectory> {
    let Value = Client
        .Json(
            &Operation::ListPhoneResources.Endpoint(&[])?,
            None,
            None,
            None,
        )
        .await?;
    ValidateDocument("PhoneDirectory", &Value)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    crate::Wire::Decode(&Value)
}

pub async fn PhoneGet(Client: &Client, Id: &str) -> Result<ArmillaryProtocol::PhoneResource> {
    let Value = Client
        .Json(
            &Operation::GetPhoneResource.Endpoint(&[("PhoneId", Identifier(Id))])?,
            None,
            None,
            None,
        )
        .await?;
    ValidateDocument("PhoneResource", &Value)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    crate::Wire::Decode(&Value)
}

pub async fn PhoneClaim(
    Client: &Client,
    Request: &ArmillaryProtocol::PhoneClaim,
) -> Result<ArmillaryProtocol::PhoneResource> {
    ValidateDocument("PhoneClaim", &json!(Request))
        .map_err(|_| Failure::New("Phone.Invalid", "Invalid phone request"))?;
    let Value = Client
        .Json(
            &Operation::ClaimPhone.Endpoint(&[])?,
            Some(json!(Request)),
            None,
            None,
        )
        .await?;
    ValidateDocument("PhoneResource", &Value)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    crate::Wire::Decode(&Value)
}

pub async fn PhoneRebind(
    Client: &Client,
    Id: &str,
    Request: &ArmillaryProtocol::PhoneRebind,
) -> Result<ArmillaryProtocol::PhoneResource> {
    ValidateDocument("PhoneRebind", &json!(Request))
        .map_err(|_| Failure::New("Phone.Invalid", "Invalid phone request"))?;
    let Value = Client
        .Json(
            &Operation::RebindPhone.Endpoint(&[("PhoneId", Identifier(Id))])?,
            Some(json!(Request)),
            None,
            None,
        )
        .await?;
    ValidateDocument("PhoneResource", &Value)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    crate::Wire::Decode(&Value)
}

pub async fn PhoneRetire(
    Client: &Client,
    Id: &str,
    Request: &ArmillaryProtocol::PhoneRetire,
) -> Result<ArmillaryProtocol::PhoneResource> {
    ValidateDocument("PhoneRetire", &json!(Request))
        .map_err(|_| Failure::New("Phone.Invalid", "Invalid phone request"))?;
    let Value = Client
        .Json(
            &Operation::RetirePhone.Endpoint(&[("PhoneId", Identifier(Id))])?,
            Some(json!(Request)),
            None,
            None,
        )
        .await?;
    ValidateDocument("PhoneResource", &Value)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    crate::Wire::Decode(&Value)
}

pub async fn PhoneControl(
    Client: &Client,
    Id: &str,
    Request: &ArmillaryProtocol::PhoneHandoffRequest,
) -> Result<ArmillaryProtocol::PhoneHandoffView> {
    ValidateDocument("PhoneHandoffRequest", &json!(Request))
        .map_err(|_| Failure::New("Phone.Invalid", "Invalid phone request"))?;
    let Value = Client
        .Json(
            &Operation::ControlPhone.Endpoint(&[("PhoneId", Identifier(Id))])?,
            Some(json!(Request)),
            None,
            None,
        )
        .await?;
    ValidateDocument("PhoneHandoffView", &Value)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    crate::Wire::Decode(&Value)
}

#[cfg(test)]
mod Tests {
    use super::*;

    #[test]
    fn EnrollmentIsPrivateToItsNode() {
        let Bindings = [Binding {
            Identity: "local-only".into(),
            Registration: Uuid::new_v4().to_string(),
            Configuration: serde_json::from_value(json!({"Device":"first","Name":"Test","Kind":"Usb",
                "Target":"local-serial","Applications":[{"Package":"org.example.test","Actions":["Observe"]}]})).unwrap(),
        }];
        Bindings[0].Check().unwrap();
        assert!(ForNode(&Bindings, None).is_empty());
        assert!(ForNode(&Bindings, Some("second")).is_empty());
        assert_eq!(ForNode(&Bindings, Some("first")).len(), 1);
        let Text = serde_json::to_string(&Bindings[0].Report(PhoneState::Offline, None)).unwrap();
        assert!(!Text.contains("local-serial"));
        assert!(!Text.contains("local-only"));
        assert!(!Text.contains("RemoteHandoff"));
        let mut OptIn = Bindings[0].clone();
        OptIn.Configuration.RemoteHandoff = Some(true);
        assert!(OptIn.Check().is_err());
        OptIn.Configuration.Isolated = true;
        assert!(OptIn.Check().is_err());
        OptIn.Configuration.Kind = PhoneKind::Emulator;
        assert!(OptIn.Check().is_err());
        OptIn.Configuration.Applications[0].Package = Control::Lab.into();
        OptIn.Check().unwrap();
    }

    #[test]
    fn UsbControlRequiresExactPerPackagePolicies() {
        let App = json!({"Package":"org.example.clock","Actions":["Launch","Tap","Observe","Screenshot","Key"]});
        let Adapter = json!({"ApplicationSha256":"a".repeat(64),"BridgeSha256":"b".repeat(64),
            "Controls":{"Activity":"org.example.Main","Back":"GoBack","Elements":[{"Id":"back","Caption":"Back","Label":"GoBack","Role":"Button","Capture":true}]}});
        let Config = json!({"Device":"Local","Name":"USB","Target":"test","Kind":"Usb","Shared":true,
            "Adapter":{"org.example.clock":Adapter,"org.example.second":Adapter},
            "Applications":[App,{"Package":"org.example.second","Actions":["Observe"]}]});
        let Check = |Value| {
            Binding {
                Identity: "test".into(),
                Registration: Uuid::new_v4().to_string(),
                Configuration: serde_json::from_value(Value).unwrap(),
            }
            .Check()
        };
        Check(Config.clone()).unwrap();
        for (Path, Value) in [
            ("/Applications/1/Package", json!("org.example.other")),
            ("/Adapter/org.example.clock/Controls/Back", json!("Missing")),
            (
                "/Adapter/org.example.clock/Controls/Elements/0/Capture",
                json!(false),
            ),
            ("/Adapter/org.example.second/Controls", json!(null)),
            ("/Applications/0/Actions", json!(["SendMessage"])),
        ] {
            let mut Modified = Config.clone();
            *Modified.pointer_mut(Path).unwrap() = Value;
            assert!(Check(Modified).is_err());
        }
    }

    #[test]
    fn PairedAdapterRequiresAnExplicitModeBothPinsAndGenericActions() {
        let mut Config = json!({"Device":"first","Name":"Test","Kind":"Usb","Target":"local-serial",
            "Isolated":true,"RemoteHandoff":true,
            "Adapter":{"ApplicationSha256":"a".repeat(64),"BridgeSha256":"b".repeat(64)},
            "Applications":[{"Package":"org.example.test","Actions":["Launch","Observe","Tap","Swipe","Key","Input"]}]});
        let Check = |Data: &serde_json::Value| {
            let Entry = Binding {
                Identity: "example".into(),
                Registration: Uuid::new_v4().to_string(),
                Configuration: serde_json::from_value(Data.clone()).unwrap(),
            };
            assert!(
                !json!(Entry.Report(PhoneState::Offline, None))
                    .to_string()
                    .contains("Sha256")
            );
            Entry.Check()
        };
        Check(&Config).unwrap();
        Config["Kind"] = json!("Emulator");
        Check(&Config).unwrap();
        let mut Shared = Config.clone();
        Shared["Shared"] = json!(true);
        assert!(Check(&Shared).is_err());
        Shared["Isolated"] = json!(false);
        Check(&Shared).unwrap();
        let Entry = Binding {
            Identity: "example".into(),
            Registration: Uuid::new_v4().to_string(),
            Configuration: serde_json::from_value(Shared.clone()).unwrap(),
        };
        let mut Original = Entry.clone();
        Original.Configuration = serde_json::from_value(Config.clone()).unwrap();
        assert_ne!(Entry.Trust(), Original.Trust());
        let Home = tempfile::tempdir().unwrap();
        WithProfile(Home.path(), |_| ((), false)).unwrap();
        WithProfile(Home.path(), |Profile| {
            Profile.Phones.push(Entry);
            assert!(Profile.Phones[0].Configuration.Controlled());
            ((), false)
        })
        .unwrap();
        for (Pointer, Value) in [
            ("/Kind", json!("Usb")),
            ("/Adapter", json!(null)),
            ("/Applications/0/Actions", json!(["Checkout"])),
            ("/Adapter/ApplicationSha256", json!("bad")),
        ] {
            let mut Other = Shared.clone();
            *Other.pointer_mut(Pointer).unwrap() = Value;
            assert!(Check(&Other).is_err());
        }
        for (Pointer, Value) in [
            ("/Isolated", json!(false)),
            ("/Adapter/BridgeSha256", json!("a".repeat(64))),
            ("/Adapter/ApplicationSha256", json!("bad")),
            ("/Applications/0/Package", json!(Control::Lab)),
            ("/Applications/0/Package", json!("org.example.bad;id")),
            ("/Applications/0/Actions", json!(["Screenshot"])),
            ("/Applications/0/Actions", json!(["SendMessage"])),
            ("/Applications/0/Actions", json!(["Checkout"])),
            ("/Applications/0/Actions", json!(["Bill"])),
        ] {
            let mut Other = Config.clone();
            *Other.pointer_mut(Pointer).unwrap() = Value;
            assert!(Check(&Other).is_err());
        }
    }

    #[test]
    fn AReusedTransportDoesNotReviveAnOldConnection() {
        let Tracker = Connections::default();
        let Read = |Transport: Option<&str>| {
            let Report = PhoneReport {
                Trust: None,
                RemoteHandoff: None,
                Registration: "one".into(),
                Kind: PhoneKind::Usb,
                Name: "Test".into(),
                State: if Transport.is_some() {
                    PhoneState::Connected
                } else {
                    PhoneState::Offline
                },
                ConnectionId: None,
                Applications: vec![],
            };
            Tracker.Refresh(vec![(Report, Transport.map(str::to_owned))])[0]
                .ConnectionId
                .clone()
        };
        let First = Read(Some("boot/1"));
        assert!(First.is_some());
        assert_eq!(First, Read(Some("boot/1")));
        assert_ne!(First, Read(Some("boot/2")));
        let Second = Read(Some("boot/2"));
        assert_eq!(Read(None), None);
        assert_ne!(Second, Read(Some("boot/2")));
    }

    #[test]
    fn AmbiguousOrMissingTransportNeverSelectsAnotherPhone() {
        let Text =
            "a device transport_id:1\nb unauthorized transport_id:2\na device transport_id:3";
        assert_eq!(Transport(Text, "a"), Err(PhoneState::Mismatch));
        assert_eq!(Transport(Text, "b"), Err(PhoneState::Unauthorized));
        assert_eq!(Transport(Text, "absent"), Err(PhoneState::Offline));
        assert_eq!(Transport("a device transport_id:7", "a"), Ok("7"));
    }
}
