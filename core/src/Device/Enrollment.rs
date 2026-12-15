//! The private membership record is the commit point. Its name depends on
//! the Host and device IDs, never on the IP address or the carrier.
use super::*;
use crate::DeviceEndpoint::{Connection as Channel, Failure as ChannelFailure};
use ArmillaryProtocol::{DeviceEndpointAddress, DeviceEndpointProfile, DevicePairingIssued};
use std::io::Read;
use zeroize::Zeroizing;

const Limit: u64 = 16384;
const Timeout: Duration = Duration::from_secs(30);

fn Input() -> Failure {
    Failure::New(
        "Device.PairingInput",
        "Expected independent Host trust and a private pairing grant",
    )
}
fn Unknown() -> Failure {
    Failure::New(
        "Device.PairingUnknown",
        "Check the Host for this device and request a rejoin grant for its ID",
    )
}
fn Missing() -> Failure {
    Failure::New(
        "Device.Unpaired",
        "No unique saved membership for this endpoint",
    )
}
pub(super) fn Busy() -> Failure {
    Failure::New(
        "Device.InUse",
        "A device connection already owns this identity",
    )
}

pub(crate) fn ChannelError(Error: ChannelFailure) -> Failure {
    match Error {
        ChannelFailure::Timeout | ChannelFailure::Disconnected | ChannelFailure::Carrier => {
            Failure::New("Connection.Failed", "Device connection unavailable")
        }
        ChannelFailure::OutcomeUnknown => Unknown(),
        ChannelFailure::PairingRejected => {
            Failure::New("Device.PairingRejected", "Pairing grant refused")
        }
        ChannelFailure::Profile => Input(),
        _ => Failure::New("Device.Verification", "Device endpoint verification failed"),
    }
}

fn Read(Path: &Path, Private: bool) -> Result<Zeroizing<Vec<u8>>> {
    let mut Options = std::fs::File::options();
    Options.read(true);
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        use std::os::unix::fs::OpenOptionsExt;
        Options.custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32);
    }
    let Link = std::fs::symlink_metadata(Path).map_err(|_| Input())?;
    if !Link.is_file() {
        return Err(Input());
    }
    let File = Options.open(Path).map_err(|_| Input())?;
    let Meta = File.metadata().map_err(|_| Input())?;
    if !Meta.is_file()
        || Meta.len() > Limit
        || (Private && crate::Platform::SharedPermissions(&Meta))
    {
        return Err(Input());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if Private && (Meta.uid() != rustix::process::geteuid().as_raw() || Meta.nlink() != 1) {
            return Err(Input());
        }
    }
    let mut Bytes = Zeroizing::new(Vec::new());
    File.take(Limit + 1)
        .read_to_end(&mut Bytes)
        .map_err(|_| Input())?;
    if Bytes.len() as u64 > Limit {
        return Err(Input());
    }
    Ok(Bytes)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    Profile: DeviceEndpointProfile,
    DeviceId: String,
    Credential: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    Legacy: Option<String>,
    /// Reached through the guest's character devices, never over a network.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    Sandbox: bool,
}
impl Saved {
    fn Identity(&self) -> String {
        format!(
            "member-{:x}",
            sha2::Sha256::digest(
                serde_json::to_vec(&(&self.Profile.Trust.HostId, &self.DeviceId)).expect("strings")
            )
        )
    }
    fn Path(&self, Dir: &Path) -> PathBuf {
        Dir.join(format!("{}.key", self.Identity()))
    }
    fn Store(&self, Dir: &Path) -> Result<()> {
        let Bytes = Zeroizing::new(serde_json::to_vec(self).map_err(|_| Unknown())?);
        if Bytes.len() as u64 > Limit {
            return Err(Unknown());
        }
        crate::Durable::ReplaceFile(&self.Path(Dir), &Bytes).map_err(|_| Unknown())
    }
}
impl Drop for Saved {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.Credential.zeroize();
    }
}

fn Records(Dir: &Path) -> Result<Vec<Saved>> {
    let mut List = vec![];
    if !Dir.try_exists().map_err(|_| Missing())? {
        return Ok(List);
    }
    for Entry in std::fs::read_dir(Dir).map_err(|_| Missing())? {
        let Path = Entry.map_err(|_| Missing())?.path();
        if Path.extension().is_none_or(|Ext| Ext != "key") {
            continue;
        }
        let Entry: Saved = serde_json::from_slice(&Read(&Path, true)?).map_err(|_| Missing())?;
        Entry.Profile.Validate().map_err(|_| Missing())?;
        if Entry.Path(Dir) != Path
            || Entry.DeviceId.is_empty()
            || Entry.Credential.trim().is_empty()
        {
            return Err(Missing());
        }
        List.push(Entry);
    }
    Ok(List)
}

pub enum GrantInput<'a> {
    File(&'a Path),
    Hidden(String),
}
impl GrantInput<'_> {
    fn Decode(self) -> Result<DevicePairingIssued> {
        let Bytes = match self {
            Self::File(Path) => Read(Path, true)?,
            Self::Hidden(Value) => Zeroizing::new(Value.into_bytes()),
        };
        if Bytes.len() as u64 > Limit {
            return Err(Input());
        }
        serde_json::from_slice(&Bytes).map_err(|_| Input())
    }
}

fn Destination(Endpoint: &str, TrustFile: &Path) -> Result<DeviceEndpointProfile> {
    let Profile = DeviceEndpointProfile {
        Address: DeviceEndpointAddress::Parse(Endpoint).map_err(|_| Input())?,
        Trust: serde_json::from_slice(&Read(TrustFile, false)?).map_err(|_| Input())?,
    };
    Profile.Validate().map_err(|_| Input())?;
    Ok(Profile)
}

pub(super) fn CheckLegacy(State: &Path, Server: &str, Id: &str) -> Result<()> {
    if Records(&State.join("members"))?
        .iter()
        .any(|Entry| Entry.Legacy.as_deref() == Some(Server) && Entry.DeviceId == Id)
    {
        return Err(Failure::New(
            "Device.Moved",
            "Use the paired device endpoint",
        ));
    }
    Ok(())
}

/// Probe with only the public trust material. Never load a pairing grant or device key.
pub async fn Verify(
    Endpoint: &str,
    TrustFile: &Path,
) -> Result<ArmillaryProtocol::DeviceConnectionStatus> {
    let Profile = Destination(Endpoint, TrustFile)?;
    let Channel = Channel::Connect(&Profile, Timeout)
        .await
        .map_err(ChannelError)?;
    Ok(Channel.Status().clone())
}

pub async fn Enroll(
    Endpoint: &str,
    TrustFile: &Path,
    InputGrant: GrantInput<'_>,
    FromServer: Option<&str>,
) -> Result<DeviceView> {
    let Profile = Destination(Endpoint, TrustFile)?;
    let Grant = InputGrant.Decode()?;
    if Grant.HostId != Profile.Trust.HostId {
        return Err(Input());
    }
    let State = StateHome()?;
    let Dir = State.join("members");
    crate::Platform::CreateDirectories(&Dir).map_err(Fault)?;
    let _Guard = Lease(&Dir.join("enroll.lock")).ok_or_else(Busy)?;
    let Rejoin = Grant.Target.Rejoin.clone();
    let mut Legacy = None;
    let mut _Earlier = None;
    let mut Retire = None;
    if let Some(Old) = FromServer {
        let Old = crate::Transport::Address(Old)?.to_string();
        let Id = Rejoin.as_deref().ok_or_else(Input)?;
        _Earlier = Some(Lease(&LockPath(&State, &Old, "lock")).ok_or_else(Busy)?);
        if !WithProfile(&State, |Profile| {
            (
                Profile
                    .Hosts
                    .get(&Old)
                    .is_some_and(|Existing| Existing == Id),
                false,
            )
        })? {
            return Err(Missing());
        }
        Retire = Some(LockPath(&State, &Old, "key"));
        Legacy = Some(Old);
    }
    let mut _Held = None;
    for Prior in Records(&Dir)? {
        let Same = Prior.Profile.Trust.HostId == Profile.Trust.HostId
            && Some(&Prior.DeviceId) == Rejoin.as_ref();
        if Prior.Profile.Address == Profile.Address && !Same {
            return Err(Failure::New(
                "Device.EndpointTaken",
                "This endpoint is already paired",
            ));
        }
        if Same {
            if Legacy.is_some() && Prior.Legacy.is_some() && Legacy != Prior.Legacy {
                return Err(Input());
            }
            if Legacy.is_none() {
                Legacy = Prior.Legacy.clone();
            }
            _Held = Some(Lease(&LockPath(&State, &Prior.Identity(), "lock")).ok_or_else(Busy)?);
        }
    }
    let Join = DeviceJoin {
        Name: Name(),
        Platform,
        Rejoin,
        Capabilities: Some(Capabilities(State).await?),
    };
    let mut Verified = Channel::Connect(&Profile, Timeout)
        .await
        .map_err(ChannelError)?;
    let Joined = Verified
        .Redeem(Grant, &Join, Timeout)
        .await
        .map_err(ChannelError)?;
    let Saved = Saved {
        Sandbox: false,
        Legacy,
        Profile,
        DeviceId: Joined.Device.Id.clone(),
        Credential: Joined
            .Credential
            .filter(|Key| !Key.trim().is_empty())
            .ok_or_else(Unknown)?,
    };
    Saved.Store(&Dir)?;
    // Once the new device key is durable, the Host has invalidated the
    // previous key. The legacy address remains a tombstone against auto-join.
    if let Some(Key) = Retire {
        crate::Profile::RemoveKey(&Key).map_err(|_| {
            Failure::New(
                "Device.Retire",
                "The old credential file could not be removed",
            )
        })?;
    }
    Ok(Joined.Device)
}

/// Verify the new address with both the saved signing keys and the
/// independently supplied pin. Renew before committing the new location.
pub async fn Switch(Previous: &str, Endpoint: &str, TrustFile: &Path) -> Result<()> {
    let Next = Destination(Endpoint, TrustFile)?;
    let Old = DeviceEndpointAddress::Parse(Previous).map_err(|_| Input())?;
    let State = StateHome()?;
    let Dir = State.join("members");
    if !Dir.is_dir() {
        return Err(Missing());
    }
    let _Gate = Lease(&Dir.join("enroll.lock")).ok_or_else(Busy)?;
    let mut Matches = Records(&Dir)?;
    if Matches
        .iter()
        .any(|Item| Item.Profile.Address == Next.Address && Item.Profile.Address != Old)
    {
        return Err(Failure::New(
            "Device.EndpointTaken",
            "This endpoint is already paired",
        ));
    }
    Matches.retain(|Item| Item.Profile.Address == Old);
    let [Prior] = Matches.as_mut_slice() else {
        return Err(Missing());
    };
    let _Lease = Lease(&LockPath(&State, &Prior.Identity(), "lock")).ok_or_else(Busy)?;
    let Known = &Prior.Profile.Trust;
    if Known.HostId != Next.Trust.HostId
        || Known.Ed25519 != Next.Trust.Ed25519
        || Known.MlDsa65 != Next.Trust.MlDsa65
    {
        return Err(ChannelError(ChannelFailure::Hello));
    }
    let Member = Client::Dedicated(Next.clone(), Prior.DeviceId.clone(), &Prior.Credential)?;
    let Checked = Renew(&Member, &Prior.DeviceId, &Reported::For(&Member).await).await?;
    if Checked.Id != Prior.DeviceId
        || Checked.Membership != ArmillaryProtocol::DeviceMembership::Active
    {
        return Err(ChannelError(ChannelFailure::Hello));
    }
    Prior.Profile = Next;
    Prior
        .Store(&Dir)
        .map_err(|_| Failure::New("File.State", "Failed to save the new device endpoint"))
}

// A switch or rejoin can finish between selecting an address and taking
// the identity lock. Never start the old client with stale trust or keys.
pub(super) fn CheckCurrent(State: &Path, Identity: &str, Member: &Client) -> Result<()> {
    if Records(&State.join("members"))?.iter().any(|Item| {
        Item.Identity() == Identity
            && Member.MatchesMembership(&Item.Profile, &Item.DeviceId, &Item.Credential)
    }) {
        Ok(())
    } else {
        Err(Missing())
    }
}

pub fn Paired(Endpoint: &str) -> Result<(Client, String)> {
    let Address = DeviceEndpointAddress::Parse(Endpoint).map_err(|_| Input())?;
    let Dir = StateHome()?.join("members");
    let mut Matches = Records(&Dir)?
        .into_iter()
        .filter(|Entry| Entry.Profile.Address == Address);
    let Saved = Matches.next().ok_or_else(Missing)?;
    if Matches.next().is_some() {
        return Err(Missing());
    }
    let Member = if Saved.Sandbox {
        Client::Sandboxed(
            Saved.Profile.clone(),
            Saved.DeviceId.clone(),
            &Saved.Credential,
            None,
        )?
    } else {
        Client::Dedicated(
            Saved.Profile.clone(),
            Saved.DeviceId.clone(),
            &Saved.Credential,
        )?
    };
    Ok((Member, Saved.Identity()))
}

/// A sandbox guest's membership: the saved one, or on its first start a new
/// one from the pairing the Host delivers through the guest's pairing port.
/// The redemption's connection then carries the device's requests.
#[cfg(target_os = "linux")]
pub async fn SandboxMember(Endpoint: &str, TrustFile: &Path) -> Result<(Client, String)> {
    use crate::DeviceEndpoint::Sandbox;
    let Profile = Destination(Endpoint, TrustFile)?;
    let State = StateHome()?;
    let Dir = State.join("members");
    crate::Platform::CreateDirectories(&Dir).map_err(Fault)?;
    let _Guard = Lease(&Dir.join("enroll.lock")).ok_or_else(Busy)?;
    let Known: Vec<Saved> = Records(&Dir)?
        .into_iter()
        .filter(|Entry| Entry.Profile.Address == Profile.Address)
        .collect();
    if let [Saved] = Known.as_slice() {
        if !Saved.Sandbox || Saved.Profile.Trust != Profile.Trust {
            return Err(Input());
        }
        return Ok((
            Client::Sandboxed(
                Saved.Profile.clone(),
                Saved.DeviceId.clone(),
                &Saved.Credential,
                None,
            )?,
            Saved.Identity(),
        ));
    }
    if !Known.is_empty() {
        return Err(Missing());
    }
    let Target = ArmillaryProtocol::DevicePairingIssue {
        Purpose: ArmillaryProtocol::DevicePairingPurpose::New,
        Rejoin: None,
    };
    let Grant = Sandbox::ReceivePairing(&Profile, &Target, Timeout)
        .await
        .map_err(ChannelError)?;
    let Join = DeviceJoin {
        Name: Name(),
        Platform,
        Rejoin: None,
        Capabilities: Some(Capabilities(State).await?),
    };
    let mut Verified = Sandbox::Connect(&Profile, Sandbox::Port::Requests, Timeout)
        .await
        .map_err(ChannelError)?;
    let Joined = Verified
        .Redeem(Grant, &Join, Timeout)
        .await
        .map_err(ChannelError)?;
    let Saved = Saved {
        Sandbox: true,
        Legacy: None,
        Profile,
        DeviceId: Joined.Device.Id.clone(),
        Credential: Joined
            .Credential
            .filter(|Key| !Key.trim().is_empty())
            .ok_or_else(Unknown)?,
    };
    Saved.Store(&Dir)?;
    Ok((
        Client::Sandboxed(
            Saved.Profile.clone(),
            Saved.DeviceId.clone(),
            &Saved.Credential,
            Some(Verified),
        )?,
        Saved.Identity(),
    ))
}

#[cfg(test)]
mod Tests {
    use super::*;

    fn Sample() -> Saved {
        let Vector: serde_json::Value = serde_json::from_str(include_str!(
            "../../../vendor/armillaryProtocolRust/deviceHello.json"
        ))
        .unwrap();
        let mut Trust = Vector["PublicKeys"].clone();
        Trust["HostId"] = Vector["Proof"]["Host"]["HostId"].clone();
        Saved {
            Profile: DeviceEndpointProfile {
                Address: DeviceEndpointAddress::Parse("192.168.10.100:8643").unwrap(),
                Trust: serde_json::from_value(Trust).unwrap(),
            },
            Credential: "only-for-tests".into(),
            DeviceId: "a".into(),
            Legacy: None,
            Sandbox: false,
        }
    }

    #[test]
    fn KeyAndLeaseStayWithTheMemberWhenTheAddressChanges() {
        let Temp = tempfile::tempdir().unwrap();
        let Dir = Temp.path();
        let mut Entry = Sample();
        Entry.Store(Dir).unwrap();
        let First = Entry.Path(Dir);
        let Lock = LockPath(Dir, &Entry.Identity(), "lock");
        let _Held = Lease(&Lock).unwrap();
        Entry.Profile.Address = DeviceEndpointAddress::Parse("wss://devices.example").unwrap();
        assert_eq!(First, Entry.Path(Dir));
        assert!(Lease(&LockPath(Dir, &Entry.Identity(), "lock")).is_none());
        Entry.Store(Dir).unwrap();
        let Kept = Records(Dir).unwrap();
        assert_eq!(Kept.len(), 1);
        assert_eq!(Kept[0].Profile.Address, Entry.Profile.Address);
        assert!(!crate::Platform::SharedPermissions(
            &std::fs::metadata(&First).unwrap()
        ));
        Entry.DeviceId = "b".into();
        assert_ne!(First, Entry.Path(Dir));
        std::fs::rename(&First, Entry.Path(Dir)).unwrap();
        assert!(Records(Dir).is_err());
    }

    #[test]
    fn StaleSelectionCannotReconnectAfterSwitchOrRejoin() {
        let Temp = tempfile::tempdir().unwrap();
        let State = Temp.path();
        let Dir = State.join("members");
        let mut Entry = Sample();
        Entry.Store(&Dir).unwrap();
        let Member = Client::Dedicated(
            Entry.Profile.clone(),
            Entry.DeviceId.clone(),
            &Entry.Credential,
        )
        .unwrap();
        let Id = Entry.Identity();
        CheckCurrent(State, &Id, &Member).unwrap();
        Entry.Profile.Address = DeviceEndpointAddress::Parse("wss://devices.example").unwrap();
        Entry.Store(&Dir).unwrap();
        assert!(CheckCurrent(State, &Id, &Member).is_err());
        Entry.Profile = Sample().Profile.clone();
        Entry.Credential = "rotated".into();
        Entry.Store(&Dir).unwrap();
        assert!(CheckCurrent(State, &Id, &Member).is_err());
    }

    #[test]
    fn MigrationBlocksImplicitRejoinOnlyOnTheOriginalMembership() {
        let Temp = tempfile::tempdir().unwrap();
        let State = Temp.path();
        let mut Entry = Sample();
        Entry.Legacy = Some("https://example.org/".into());
        Entry.Store(&State.join("members")).unwrap();
        assert_eq!(
            CheckLegacy(State, "https://example.org/", "a")
                .unwrap_err()
                .Code,
            "Device.Moved"
        );
        assert!(CheckLegacy(State, "https://example.org/", "other").is_ok());
        assert!(CheckLegacy(State, "https://other.example/", "a").is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn PrivateInputRejectsLinksSharedModesAndUnboundedFiles() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let Temp = tempfile::tempdir().unwrap();
        let Path = Temp.path().join("grant");
        let Other = Temp.path().join("other");
        std::fs::write(&Path, b"test").unwrap();
        std::fs::set_permissions(&Path, std::fs::Permissions::from_mode(0o640)).unwrap();
        assert!(Read(&Path, true).is_err());
        std::fs::set_permissions(&Path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(Read(&Path, true).is_ok());
        symlink(&Path, &Other).unwrap();
        assert!(Read(&Other, true).is_err());
        std::fs::write(&Path, vec![0; Limit as usize + 1]).unwrap();
        assert!(Read(&Path, true).is_err());
        assert!(Read(Temp.path(), true).is_err());
        let Invalid =
            GrantInput::Hidden(r#"{"Credential":"never-log","Credential":"twice"}"#.into())
                .Decode()
                .unwrap_err();
        assert!(!format!("{Invalid:?}").contains("never-log"));
    }

    #[tokio::test]
    async fn MembershipRejectsManagementAndForeignDeviceRequestsBeforeDialing() {
        let Entry = Sample();
        let Member = Client::Dedicated(
            Entry.Profile.clone(),
            Entry.DeviceId.clone(),
            &Entry.Credential,
        )
        .unwrap();
        let (Id, Speaker) = super::super::Member(&Member).await.unwrap();
        assert_eq!(Id, "a");
        assert_eq!(
            ListDevices(&Speaker).await.unwrap_err().Code,
            "Device.Verification"
        );
        let Route = Operation::RenewDeviceLease
            .Endpoint(&[("DeviceId", Identifier("foreign"))])
            .unwrap();
        assert_eq!(
            Speaker
                .Json(&Route, Some(json!({})), None, None)
                .await
                .unwrap_err()
                .Code,
            "Device.Verification"
        );
    }
}
