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
            Read(Base, "generation")?,
            Read(Base, "epoch")?
        ])
        .to_string(),
    ));
    Ok(View {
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
    let Marker = Read(Base, "hold")?.ok_or_else(Stale)?;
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

async fn MessageView(
    LiveSlot: &Slot,
    Transport: &str,
    Args: &Packet,
    Current: &mut View,
    Binding: &Binding,
) -> Outcome<()> {
    let Ok(mut Guard) = LiveSlot.0.try_lock() else {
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
    let Ok((View, Revision)) = Business::Read(Transport, Kind, &Page.View.Id).await else {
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
    let Verify = || async {
        let Listing = Adb(&["devices", "-l"]).await.map_err(|_| Stale())?;
        let Observed = Probe(&Listing, &Binding.Configuration)
            .await
            .map_err(|_| Stale())?;
        let Transport = Connection(&Base, &Observed.Transport)?;
        let Current = Resolve()?;
        if Current.Trust() != Binding.Trust()
            || Observed.Identity != Binding.Identity
            || Current.Identity != Binding.Identity
            || Current.Configuration.Target != Binding.Configuration.Target
            || !crate::DeviceStateLock(&Tracker.Links)
                .get(&Args.Registration)
                .is_some_and(|Link| {
                    Link.Id == Args.ConnectionId
                        && Link.Transport == Transport
                        && Link.Trust.as_ref() == Some(&Binding.Trust())
                })
        {
            return Err(Stale());
        }
        Deadline(&Args)?;
        Ok(Observed
            .Transport
            .rsplit_once('/')
            .ok_or_else(Stale)?
            .1
            .to_string())
    };
    let _Operator = Lock(&Base, "operator")?;
    let Transport = Verify().await?;
    if let Some(Action) = Args.Fence.as_deref() {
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
            ScreenUrl: None,
            Preview: None,
        });
    }
    let mut Current = Inspect(&Base, &Args)?;
    let Version = Transaction(&Base, &Transport, &Args, &mut Current).await?;
    if Current.State == "Busy" && Args.Request.Operation == "Inspect" {
        let LiveSlot = crate::DeviceStateLock(&Tracker.Links)
            .get(&Args.Registration)
            .filter(|L| L.Id == Args.ConnectionId)
            .map(|L| L.Slot.clone())
            .ok_or_else(Stale)?;
        MessageView(&LiveSlot, &Transport, &Args, &mut Current, &Binding).await?;
    }
    Deadline(&Args)?;
    let Some(Action) = Transition(&Args, &Current)? else {
        return Ok(Current);
    };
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
