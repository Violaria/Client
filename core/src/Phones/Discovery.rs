//! Only the explicitly selected mobile connector may offer inventory. Tickets are
//! local to the current stream, never persisted or accepted as ADB arguments.
use super::*;
use ArmillaryProtocol::{
    DeviceFault, LimitPhoneCandidateSeconds, PhoneDiscoveryDispatch, PhoneRegistered,
    PhoneScanResult, PhoneSelection, PhoneTarget,
};
use serde_json::Value;
use tokio::sync::Mutex as AsyncMutex;

struct Offer {
    Target: String,
    Kind: PhoneKind,
    Seen: Observed,
    Expires: u64,
}

#[derive(Default)]
pub(super) struct Offers(AsyncMutex<HashMap<String, Offer>>);

type Outcome<T> = std::result::Result<T, DeviceFault>;
fn Now() -> u64 {
    chrono::Utc::now().timestamp_millis() as u64
}
fn Stale() -> DeviceFault {
    FolderWorkspace::Fault("Phone.Stale", "Scan the node again")
}
fn Lost() -> DeviceFault {
    FolderWorkspace::Fault("Phone.Offline", "Android discovery unavailable")
}

fn Targets(Text: &str) -> Vec<&str> {
    Text.lines()
        .filter_map(|Line| {
            let mut Fields = Line.split_whitespace();
            let Target = Fields.next()?;
            (Fields.next() == Some("device")
                && Target.len() <= 256
                && Target
                    .bytes()
                    .all(|B| B.is_ascii_alphanumeric() || b".:_-".contains(&B))
                && Transport(Text, Target).is_ok())
            .then_some(Target)
        })
        .take(LimitPhonesPerDevice as usize)
        .collect()
}

async fn Scan(State: &Path, Pending: &mut HashMap<String, Offer>) -> Outcome<Value> {
    Pending.clear();
    let Home = State.to_owned();
    let Existing = tokio::task::spawn_blocking(move || {
        WithProfile(&Home, |Profile| (Profile.Phones.clone(), false))
    })
    .await
    .map_err(|_| Lost())?
    .map_err(|_| Lost())?;
    let Listing = Adb(&["devices", "-l"]).await.map_err(|_| Lost())?;
    let Targets = Targets(&Listing);
    let Found =
        futures_util::future::join_all(Targets.iter().map(|Target| Identify(&Listing, Target)))
            .await;
    let ExpiresMs = Now() + LimitPhoneCandidateSeconds * 1000;
    let mut Items = Vec::new();
    for (Target, Probe) in Targets.iter().zip(&Found) {
        let Ok((Kind, Seen)) = Probe else { continue };
        if Existing
            .iter()
            .any(|B| B.Identity == Seen.Identity || B.Configuration.Target == *Target)
            || Found
                .iter()
                .flatten()
                .filter(|(_, Other)| Other.Identity == Seen.Identity)
                .count()
                != 1
        {
            continue;
        }
        let Ticket = Uuid::new_v4().to_string();
        let mut Number = Existing.len() + Items.len() + 1;
        while Existing
            .iter()
            .any(|B| B.Configuration.Name == format!("Android #{Number}"))
            || Items
                .iter()
                .any(|Item: &PhoneTarget| Item.Name == format!("Android #{Number}"))
        {
            Number += 1;
        }
        Items.push(PhoneTarget {
            Ticket: Ticket.clone(),
            Name: format!("Android #{Number}"),
            Kind: Kind.clone(),
        });
        Pending.insert(
            Ticket,
            Offer {
                Target: Target.to_string(),
                Kind: Kind.clone(),
                Seen: Observed {
                    Identity: Seen.Identity.clone(),
                    Transport: Seen.Transport.clone(),
                },
                Expires: ExpiresMs,
            },
        );
    }
    Ok(json!(PhoneScanResult { Items, ExpiresMs }))
}

impl Offer {
    fn Matches(&self, Kind: &PhoneKind, Current: &Observed, Time: u64) -> bool {
        Time < self.Expires
            && *Kind == self.Kind
            && Current.Identity == self.Seen.Identity
            && Current.Transport == self.Seen.Transport
    }
}

async fn Register(
    State: &Path,
    Pick: PhoneSelection,
    Entry: Offer,
    Deadline: u64,
) -> Outcome<Value> {
    let Listing = Adb(&["devices", "-l"]).await.map_err(|_| Lost())?;
    let (Kind, Current) = Identify(&Listing, &Entry.Target)
        .await
        .map_err(|_| Stale())?;
    if !Entry.Matches(&Kind, &Current, Now()) {
        return Err(Stale());
    }
    let Registration = Uuid::new_v4().to_string();
    let Binding = Binding {
        Registration: Registration.clone(),
        Identity: Current.Identity,
        Configuration: Configuration {
            InputDriver: Control::Input::Selection::default(),
            Device: Pick.Device,
            Name: Pick.Name,
            Target: Entry.Target,
            Kind,
            Adapter: None,
            Isolated: false,
            Shared: false,
            RemoteHandoff: None,
            Applications: Vec::new(),
        },
    };
    Binding.Check().map_err(|_| Stale())?;
    Save(State.to_owned(), Binding, Some(Deadline.min(Entry.Expires)))
        .await
        .map_err(|Error| {
            if Error.Code == "Phone.Duplicate" {
                FolderWorkspace::Fault("Phone.Duplicate", "Target or name already registered")
            } else {
                Stale()
            }
        })?;
    Ok(json!(PhoneRegistered { Registration }))
}

pub(super) async fn Dispatch(
    State: &Path,
    Node: &str,
    Tracker: &Connections,
    Data: &Value,
) -> Outcome<Value> {
    ValidateDocument("PhoneDiscoveryDispatch", Data).map_err(|_| Stale())?;
    let Args: PhoneDiscoveryDispatch = serde_json::from_value(Data.clone()).map_err(|_| Stale())?;
    let Now = Now();
    if Args.Device != Node || Args.DeadlineMs <= Now || Args.DeadlineMs - Now > 15_000 {
        return Err(Stale());
    }
    let mut Pending = Tracker.Discovery.0.try_lock().map_err(|_| Stale())?;
    let Some(Pick) = Args.Selection else {
        return Scan(State, &mut Pending).await;
    };
    if Pick.Device != Node {
        return Err(Stale());
    }
    let Entry = Pending.remove(&Pick.Ticket).ok_or_else(Stale)?;
    let Reply = Register(State, Pick, Entry, Args.DeadlineMs).await?;
    Tracker.Changed.notify_one();
    Ok(Reply)
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn OnlyUniqueAuthorizedTransportsAreOffered() {
        let Text = "List of devices attached\nA device transport_id:3\nB unauthorized transport_id:4\nC offline transport_id:6\nD device transport_id:8\nD device transport_id:9\n";
        assert_eq!(Targets(Text), vec!["A"]);
    }
    #[test]
    fn ConfirmationPinsTransportIdentityKindAndExpiry() {
        let Seen = |Id: &str, Transport: &str| Observed {
            Identity: Id.into(),
            Transport: Transport.into(),
        };
        let Offer = Offer {
            Target: "test".into(),
            Kind: PhoneKind::Usb,
            Seen: Seen("a", "b"),
            Expires: 10,
        };
        assert!(Offer.Matches(&PhoneKind::Usb, &Seen("a", "b"), 9));
        assert!(!Offer.Matches(&PhoneKind::Usb, &Seen("a", "b"), 10));
        assert!(!Offer.Matches(&PhoneKind::Emulator, &Seen("a", "b"), 9));
        assert!(!Offer.Matches(&PhoneKind::Usb, &Seen("c", "b"), 9));
        assert!(!Offer.Matches(&PhoneKind::Usb, &Seen("a", "d"), 9));
    }
}
