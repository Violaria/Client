//! A heartbeat only reports whether agents are blocked. Operator transitions
//! require a fresh inspection and a receipt from this specific connection.
use super::*;
use ArmillaryProtocol::{PhoneHandoffDispatch as Packet, PhoneHandoffView as View};

fn Read(Base: &Path, Suffix: &str) -> Outcome<Option<String>> {
    match std::fs::read_to_string(Base.with_extension(Suffix)) {
        Ok(Text) => Ok(Some(Text)),
        Err(Error) if Error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(Deny()),
    }
}

fn Inspect(Base: &Path, Args: &Packet) -> Outcome<View> {
    let Hold = Read(Base, "hold")?;
    let Idle = match Lock(Base, "lock") {
        Ok(Guard) => Some(Guard),
        Err(E) if E.Code == "Phone.Busy" => None,
        Err(E) => return Err(E),
    };
    let State = if Idle.is_some()
        && Base
            .with_extension("pending")
            .try_exists()
            .map_err(|_| Deny())?
    {
        "Review"
    } else if let Some(Marker) = &Hold {
        match Marker.split(':').collect::<Vec<_>>().as_slice() {
            [Id, Phase, Nonce] if *Id == Args.Registration && Uuid::parse_str(Nonce).is_ok() => {
                match *Phase {
                    "Pause" | "Checkout" | "Bill" => "Paused",
                    "Human" if Idle.is_some() => "Human",
                    _ => "Local",
                }
            }
            _ => "Local",
        }
    } else if crate::Interaction::Interrupted(Base) {
        "Paused"
    } else if Idle.is_some() {
        "Ready"
    } else {
        "Busy"
    };
    let Version = hex::encode(sha2::Sha256::digest(
        json!([
            Args.Request.PhoneId,
            Args.Registration,
            Args.ConnectionId,
            State,
            Hold,
            Read(Base, "contact")?,
            Read(Base, "generation")?,
            crate::Interaction::StopEpoch(Base)?,
            Read(Base, "epoch")?
        ])
        .to_string(),
    ));
    Ok(View {
        ActionVersion: None,
        ScreenUrl: None,
        Preview: None,
        PhoneId: Args.Request.PhoneId.clone(),
        State: State.into(),
        Version,
    })
}

fn Transition(Args: &Packet, Current: &View) -> Outcome<Option<Handoff>> {
    let Request = &Args.Request;
    if Request.Operation == "Inspect" {
        return Ok(None);
    }
    if Request.Version.as_ref() != Some(&Current.Version) {
        return Err(Stale());
    }
    Ok(Some(
        match (Request.Operation.as_str(), Current.State.as_str()) {
            ("Pause", "Ready" | "Busy") => Handoff::Pause,
            ("Takeover", "Ready" | "Busy" | "Paused") => Handoff::Takeover,
            ("Return", "Paused" | "Human") => Handoff::Return,
            _ => return Err(Protected()),
        },
    ))
}

fn Deadline(Args: &Packet) -> Outcome<()> {
    let Now = chrono::Utc::now().timestamp_millis() as u64;
    if Args.DeadlineMs <= Now || Args.DeadlineMs - Now > 15_000 {
        return Err(Stale());
    }
    Ok(())
}

// Bind a paused transaction to the exact current summary, including the
// activity instance. Keep no address, amount or account number on disk.
async fn Transaction(
    Base: &Path,
    Transport: &str,
    Args: &Packet,
    Current: &mut View,
) -> Outcome<Option<String>> {
    if Current.State != "Paused" {
        return Ok(None);
    }
    let Some(Marker) = Read(Base, "hold")? else {
        // Contact pauses do not carry a transaction marker.
        return Ok(None);
    };
    let mut Fields = Marker.split(':');
    if Fields.next() != Some(Args.Registration.as_str()) {
        return Err(Stale());
    }
    let Kind = match Fields.next() {
        Some("Checkout") => PhoneAction::Checkout,
        Some("Bill") => PhoneAction::Bill,
        _ => return Ok(None),
    };
    let Id = Fields.next().ok_or_else(Stale)?;
    let (View, Revision) = Business::Read(Transport, &Kind, Id).await?;
    Current.Version = hex::encode(sha2::Sha256::digest(
        json!([Current.Version, Revision, View]).to_string(),
    ));
    Current.Preview = Some(View);
    Ok(Some(Current.Version.clone()))
}

async fn MessageView<F: Future<Output = Outcome<String>>>(
    LiveSlot: &Slot,
    Verify: impl FnOnce() -> F,
    Args: &Packet,
    Current: &mut View,
    Binding: &Binding,
) -> Outcome<()> {
    let Ok(mut Guard) = LiveSlot.Lease.try_lock() else {
        return Ok(());
    };
    let Some(Held) = Guard.as_mut().filter(|H| {
        H.PhoneId == Args.Request.PhoneId && H.ConnectionId == Args.ConnectionId && H.Permit.Valid()
    }) else {
        return Ok(());
    };
    let Some(Page) = Held
        .Page
        .as_mut()
        .filter(|Page| Page.View.Until > Instant::now())
    else {
        return Ok(());
    };
    let Some(Kind @ (PhoneAction::OpenChat | PhoneAction::SendMessage)) = Page.Business.as_ref()
    else {
        return Ok(());
    };
    if !Binding
        .Configuration
        .Applications
        .iter()
        .any(|App| App.Package == Lab && App.Actions.contains(Kind))
    {
        return Ok(());
    }
    Page.Viewed = false;
    // Invalidating a message must not disable the operator's pause button.
    let Read = async { Business::Read(&Verify().await?, Kind, &Page.View.Id).await };
    let Ok((View, Revision)) = Read.await else {
        Held.Page = None;
        return Ok(());
    };
    if Revision != Page.View.Revision || Page.View.Until <= Instant::now() || !Held.Permit.Valid() {
        Held.Page = None;
        return Ok(());
    }
    Deadline(Args)?;
    Page.Viewed = true;
    Current.Preview = Some(View);
    Ok(())
}

pub(super) async fn Dispatch(
    State: &Path,
    Node: &str,
    Tracker: &Connections,
    Value: &Value,
) -> Outcome<View> {
    ValidateDocument("PhoneHandoffDispatch", Value).map_err(|_| Deny())?;
    let Args: Packet = serde_json::from_value(Value.clone()).map_err(|_| Deny())?;
    Deadline(&Args)?;
    let Resolve = || {
        if Args.Fence.is_some() {
            BindingFor(State, Node, &Args.Registration)
                .filter(|B| B.Configuration.Controlled() || B.Configuration.Applications.is_empty())
        } else {
            EnrollmentFor(State, Node, &Args.Registration)
                .filter(|Entry| Entry.Configuration.RemoteHandoff == Some(true))
        }
        .ok_or_else(Deny)
    };
    let Binding = Resolve()?;
    let Base = Paths(State, &Binding.Identity);
    // The connection the operator inspected, as last confirmed by a probe.
    // This check never waits for the phone, so a pause can rely on it alone.
    let Linked = || {
        let Current = Resolve()?;
        if Current.Trust() != Binding.Trust()
            || Current.Identity != Binding.Identity
            || Current.Configuration.Target != Binding.Configuration.Target
        {
            return Err(Stale());
        }
        let Link = crate::DeviceStateLock(&Tracker.Links)
            .get(&Args.Registration)
            .filter(|Link| {
                Link.Id == Args.ConnectionId
                    && Link.Trust.as_ref() == Some(&Binding.Trust())
                    && CurrentEpoch(&Base, &Link.Transport)
            })
            .cloned()
            .ok_or_else(Stale)?;
        Deadline(&Args)?;
        Ok(Link)
    };
    let Verify = || async {
        let Listing = Adb(&["devices", "-l"]).await.map_err(|_| Stale())?;
        let Observed = Probe(&Listing, &Binding.Configuration)
            .await
            .map_err(|_| Stale())?;
        if Observed.Identity != Binding.Identity
            || Linked()?.Transport != Connection(&Base, &Observed.Transport)?
        {
            return Err(Stale());
        }
        Ok(Observed
            .Transport
            .rsplit_once('/')
            .ok_or_else(Stale)?
            .1
            .to_string())
    };
    let Operator = Turn(&Base).await?;
    if let Some(Action) = Args.Fence.as_deref() {
        Verify().await?;
        if Args.Request.Operation != "Inspect" {
            return Err(Deny());
        }
        let Revision = Args.BindingRevision.ok_or_else(Deny)?;
        let _Idle = Lock(&Base, "lock")?;
        CheckStop(&Base)?;
        Deadline(&Args)?;
        Fence(
            &Base,
            &Args.Registration,
            &Args.Request.PhoneId,
            Revision,
            &Binding.Trust(),
            Action,
        )?;
        return Ok(View {
            PhoneId: Args.Request.PhoneId,
            State: "Ready".into(),
            Version: Binding.Trust(),
            ActionVersion: None,
            ScreenUrl: None,
            Preview: None,
        });
    }
    let Link = Linked()?;
    let mut Current = Inspect(&Base, &Args)?;
    if Args.Request.Operation == "Inspect" {
        // Reading the phone can take seconds. Leave the turn to a transition
        // and report only a state that is still current afterwards.
        drop(Operator);
        let Before = Current.Version.clone();
        if Current.State == "Busy" {
            Current.ActionVersion = Link.Slot.ActionVersion();
            if Current.ActionVersion.is_none() {
                MessageView(&Link.Slot, Verify, &Args, &mut Current, &Binding).await?;
            }
        } else if Current.State != "Ready" {
            let Transport = Verify().await?;
            Transaction(&Base, &Transport, &Args, &mut Current).await?;
        }
        if Current.Preview.is_some() || !matches!(Current.State.as_str(), "Ready" | "Busy") {
            let _Operator = Turn(&Base).await?;
            Linked()?;
            if Inspect(&Base, &Args)?.Version != Before {
                return Err(Stale());
            }
        }
        return Ok(Current);
    }
    if Args.Request.Operation == "Stop" && Current.State == "Busy" {
        Link.Slot
            .StopAction(Args.Request.Version.as_deref().ok_or_else(Stale)?)?;
        // The input helper may retain the physical lock beyond cancellation.
        // A pause issued meanwhile must not wait for that release.
        drop(Operator);
        drop(crate::Interaction::WaitIdle(&Base).await?);
        return Inspect(&Base, &Args);
    }
    // While an agent can still act, the hold is written before the phone is
    // asked anything. An unreachable phone must not keep its input running.
    let Version = if Current.State == "Paused" {
        let Transport = Verify().await?;
        Transaction(&Base, &Transport, &Args, &mut Current).await?
    } else {
        None
    };
    Deadline(&Args)?;
    let Action = Transition(&Args, &Current)?.ok_or_else(Deny)?;
    let Confirm = || async {
        let Transport = Verify().await?;
        if Version.is_some() {
            let mut Live = Inspect(&Base, &Args)?;
            if Transaction(&Base, &Transport, &Args, &mut Live).await? != Version {
                return Err(Stale());
            }
        }
        Deadline(&Args)
    };
    let Result = ChangeLocked(&Base, Action, Some(&Args.Registration), Confirm).await;
    let mut Next = Inspect(&Base, &Args)?;
    if Next.State == "Review" {
        return Ok(Next);
    }
    Result?;
    if Action == Handoff::Return {
        // The epoch changed. Publish the replacement connection immediately.
        Tracker.Changed.notify_one();
        Next.State = "Returned".into();
    }
    Ok(Next)
}

// A link names the epoch in which it was probed. A return replaces the epoch.
fn CurrentEpoch(Base: &Path, Transport: &str) -> bool {
    Transport
        .rsplit_once('/')
        .is_some_and(|(Probed, _)| Connection(Base, Probed).is_ok_and(|Now| Now == Transport))
}

// Operators on several pages take short turns. Only a transition that waits
// for the phone keeps the turn long enough for another operator to see Busy.
async fn Turn(Base: &Path) -> Outcome<File> {
    let Until = Instant::now() + Duration::from_secs(1);
    loop {
        match Lock(Base, "operator") {
            Err(Error) if Error.Code == "Phone.Busy" && Instant::now() < Until => {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Result => return Result,
        }
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[tokio::test]
    async fn RemoteTransitionsFenceStaleForeignAndLocalOperators() {
        let Home = tempfile::tempdir().unwrap();
        let Base = &Paths(Home.path(), "lab");
        let mut Args = Packet {
            Fence: None,
            BindingRevision: None,
            Registration: "a".into(),
            ConnectionId: "one".into(),
            DeadlineMs: 0,
            Request: ArmillaryProtocol::PhoneHandoffRequest {
                PhoneId: "p".into(),
                Operation: "Pause".into(),
                Version: None,
            },
        };
        assert!(Deadline(&Args).is_err());
        let Lease = Lock(Base, "lock").unwrap();
        let Busy = Inspect(Base, &Args).unwrap();
        assert_eq!(Busy.State, "Busy");
        Args.Request.Version = Some(Busy.Version.clone());
        assert!(Transition(&Args, &Busy).unwrap() == Some(Handoff::Pause));
        ChangeLocked(Base, Handoff::Pause, Some("a"), || async {
            Ok::<(), DeviceFault>(())
        })
        .await
        .unwrap();
        let Paused = Inspect(Base, &Args).unwrap();
        assert_eq!(Paused.State, "Paused");
        assert!(Transition(&Args, &Paused).is_err());
        drop(Lease);
        assert!(
            ChangeLocked(Base, Handoff::Takeover, Some("a"), || async {
                Err(Stale())
            })
            .await
            .is_err()
        );
        assert_eq!(Inspect(Base, &Args).unwrap().State, "Paused");
        ChangeLocked(Base, Handoff::Takeover, Some("a"), || async {
            Ok::<(), DeviceFault>(())
        })
        .await
        .unwrap();
        let Human = Inspect(Base, &Args).unwrap();
        assert_eq!(Human.State, "Human");
        Args.Request.Operation = "Return".into();
        Args.Request.Version = Some(Paused.Version);
        assert!(Transition(&Args, &Human).is_err());
        Args.Registration = "b".into();
        let Foreign = Inspect(Base, &Args).unwrap();
        assert_eq!(Foreign.State, "Local");
        Args.Request.Version = Some(Foreign.Version.clone());
        assert!(Transition(&Args, &Foreign).is_err());
        Args.Registration = "a".into();
        std::fs::write(Base.with_extension("pending"), "lost").unwrap();
        assert_eq!(Inspect(Base, &Args).unwrap().State, "Review");
        assert!(Change(Base, Handoff::Return).await.is_err());
        std::fs::remove_file(Base.with_extension("pending")).unwrap();
        Change(Base, Handoff::Pause).await.unwrap();
        assert_eq!(Inspect(Base, &Args).unwrap().State, "Local");
        Change(Base, Handoff::Return).await.unwrap();
        assert_eq!(Inspect(Base, &Args).unwrap().State, "Ready");
    }
}

#[cfg(test)]
mod Unreachable {
    use super::*;

    // The enrolled target has no transport, so every probe of it fails.
    struct Bench {
        Home: tempfile::TempDir,
        Entry: Binding,
        Tracker: Connections,
        Connection: String,
    }
    impl Bench {
        fn New() -> Self {
            let Home = tempfile::tempdir().unwrap();
            let Entry: Binding = serde_json::from_value(json!({
                "Identity":"unplugged","Registration":Uuid::new_v4().to_string(),
                "Configuration":{"Device":"lab","Name":"Lab","Target":"emulator-1","Kind":"Emulator",
                    "Isolated":true,"RemoteHandoff":true,
                    "Applications":[{"Package":Lab,"Actions":["Observe","Tap"]}]}
            }))
            .unwrap();
            WithProfile(Home.path(), |P| {
                P.Phones.push(Entry.clone());
                ((), true)
            })
            .unwrap();
            let mut Bench = Self {
                Home,
                Entry,
                Tracker: Default::default(),
                Connection: String::new(),
            };
            Bench.Connection = Bench.Connect();
            Bench
        }
        fn Base(&self) -> PathBuf {
            Paths(self.Home.path(), &self.Entry.Identity)
        }
        fn Connect(&self) -> String {
            let Key = Connection(&self.Base(), "boot/7").unwrap();
            self.Tracker.Refresh(vec![(
                self.Entry.Report(PhoneState::Connected, None),
                Some(Key),
            )])[0]
                .ConnectionId
                .clone()
                .unwrap()
        }
        async fn Send(&self, Operation: &str, Version: Option<&str>) -> Outcome<View> {
            let mut Request = json!({"PhoneId":"a".repeat(64),"Operation":Operation});
            if let Some(Version) = Version {
                Request["Version"] = json!(Version);
            }
            let Packet = json!({"Registration":self.Entry.Registration,"ConnectionId":self.Connection,
                "DeadlineMs":chrono::Utc::now().timestamp_millis() + 15_000,"Request":Request});
            Dispatch(self.Home.path(), "lab", &self.Tracker, &Packet).await
        }
    }

    #[tokio::test]
    async fn PauseAndTakeoverStopTheAgentWithoutReachingThePhone() {
        for Operation in ["Pause", "Takeover"] {
            let Bench = Bench::New();
            let Permit = Permit::Acquire(&Bench.Base(), LeaseTime).unwrap();
            let mut Stop = Permit.Subscribe(&Bench.Base());
            let Busy = Bench.Send("Inspect", None).await.unwrap();
            assert_eq!(Busy.State, "Busy");
            let Agent = async {
                assert!(Stop.changed().await.is_err());
                drop(Permit);
            };
            let (Reply, ()) = tokio::time::timeout(Duration::from_secs(3), async {
                tokio::join!(Bench.Send(Operation, Some(&Busy.Version)), Agent)
            })
            .await
            .unwrap();
            // A takeover still needs the phone itself before a person may act.
            match Operation {
                "Pause" => assert_eq!(Reply.unwrap().State, "Paused"),
                _ => assert_eq!(Reply.unwrap_err().Code, "Phone.Stale"),
            }
            let Hold = std::fs::read_to_string(Bench.Base().with_extension("hold")).unwrap();
            assert!(Hold.starts_with(&format!("{}:Pause:", Bench.Entry.Registration)));
            assert!(Permit::Acquire(&Bench.Base(), LeaseTime).is_err());
        }
    }

    #[tokio::test]
    async fn PauseStillRequiresTheInspectedConnectionAndVersion() {
        let mut Bench = Bench::New();
        let Ready = Bench.Send("Inspect", None).await.unwrap();
        assert_eq!(Ready.State, "Ready");
        assert_eq!(
            Bench
                .Send("Pause", Some(&"0".repeat(64)))
                .await
                .unwrap_err()
                .Code,
            "Phone.Stale"
        );
        let Current = std::mem::replace(&mut Bench.Connection, Uuid::new_v4().to_string());
        assert!(Bench.Send("Pause", Some(&Ready.Version)).await.is_err());
        Bench.Connection = Current;
        // A return elsewhere starts a new epoch before the next heartbeat.
        Change(&Bench.Base(), Handoff::Pause).await.unwrap();
        Change(&Bench.Base(), Handoff::Return).await.unwrap();
        assert!(Bench.Send("Inspect", None).await.is_err());
        assert!(!Bench.Base().with_extension("hold").exists());
        Bench.Connection = Bench.Connect();
        let Ready = Bench.Send("Inspect", None).await.unwrap();
        Bench.Send("Pause", Some(&Ready.Version)).await.unwrap();
    }

    #[tokio::test]
    async fn OperatorsOnSeveralPagesWaitForAShortTurn() {
        let Bench = Bench::New();
        let Views = futures_util::future::join_all((0..8).map(|_| Bench.Send("Inspect", None)));
        for View in Views.await {
            assert!(matches!(View.unwrap().State.as_str(), "Ready" | "Busy"));
        }
        let Other = Lock(&Bench.Base(), "operator").unwrap();
        let Release = async {
            tokio::time::sleep(Duration::from_millis(60)).await;
            drop(Other);
        };
        let (Reply, ()) = tokio::join!(Bench.Send("Inspect", None), Release);
        Reply.unwrap();
    }
}

// A sealed registration is a permanent tombstone, even after a process restart.
// Use a separate file per registration so a late packet cannot replace a new one.
fn Marker(Registration: &str) -> String {
    format!(
        "binding-{}",
        hex::encode(sha2::Sha256::digest(Registration.as_bytes()))
    )
}

fn Fence(
    Base: &Path,
    Registration: &str,
    Phone: &str,
    Revision: u64,
    Trust: &str,
    Action: &str,
) -> Outcome<()> {
    let Suffix = Marker(Registration);
    let Old = Read(Base, &Suffix)?;
    let Active = json!([Phone, Revision, Trust]).to_string();
    let Sealed = json!(["Sealed", Phone, Revision]).to_string();
    let Next = match (Action, Old.as_deref()) {
        ("Bind", None) => Active,
        ("Bind", Some(Text)) if Text == Active => return Ok(()),
        ("Seal", Some(Text)) if Text == Sealed => return Ok(()),
        ("Seal", Some(Text)) if Text == Active => Sealed,
        ("Seal", None) if Revision == 1 => Sealed,
        _ => return Err(Stale()),
    };
    crate::Durable::ReplaceFile(&Base.with_extension(Suffix), Next.as_bytes()).map_err(|_| Deny())
}

pub(super) fn VerifyBinding(Base: &Path, Request: &PhoneDispatch, Trust: &str) -> Outcome<()> {
    let Current = Read(Base, &Marker(&Request.Registration))?;
    let Expected = Request
        .BindingRevision
        .map(|Rev| json!([Request.PhoneId, Rev, Trust]).to_string());
    if Current == Expected {
        Ok(())
    } else {
        Err(Stale())
    }
}

#[cfg(test)]
mod Fences {
    use super::*;
    #[test]
    fn SealedRegistrationRejectsReactivationAndPolicyChanges() {
        let Home = tempfile::tempdir().unwrap();
        let Base = Paths(Home.path(), "test");
        Fence(&Base, "old", "p", 1, "t", "Bind").unwrap();
        assert!(Fence(&Base, "old", "p", 1, "changed", "Bind").is_err());
        for _ in 0..2 {
            Fence(&Base, "old", "p", 1, "t", "Seal").unwrap();
        }
        assert!(Fence(&Base, "old", "p", 1, "t", "Bind").is_err());
        Fence(&Base, "new", "p", 2, "t", "Bind").unwrap();
        assert!(Fence(&Base, "new", "q", 2, "t", "Bind").is_err());
    }
}
