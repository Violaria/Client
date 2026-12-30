//! The physical lock is shared by all Host connections on the node. Only
//! isolated enrollments with a checked application can invoke a bridge.
mod Business;
mod Operator;
mod Review;
pub use Review::{Decision, Reconcile, Review};
pub(super) mod Input;
mod Interrupt;
mod Pages;
mod Visual;
use super::*;
use crate::Interaction::{Barrier, ChangeLocked, Observation, Pending, Permit};
use ArmillaryProtocol::{
    DeviceFault, LimitPhoneLeaseSeconds, PhoneAction, PhoneControl, PhoneDispatch, PhoneElement,
    PhoneObservation, PhoneOperation, ToolCall,
};
use FolderWorkspace::{Answer, Entry, Fault, Reply};
use Pages::{CommandFor, Observe};
use serde_json::Value;
use std::fs::File;
use tokio::time::Instant;

pub(super) const Lab: &str = "org.armillary.fixture";
const LeaseTime: Duration = Duration::from_secs(LimitPhoneLeaseSeconds);
type Outcome<T> = std::result::Result<T, DeviceFault>;
fn Stale() -> DeviceFault {
    Fault("Phone.Stale", "Phone state changed")
}
fn Deny() -> DeviceFault {
    Fault("Phone.Denied", "Phone action unavailable")
}
fn Busy() -> DeviceFault {
    Fault("Phone.Busy", "Phone is in use")
}
fn Protected() -> DeviceFault {
    Fault("Phone.Protected", "Phone is under human control")
}
fn Unknown() -> DeviceFault {
    let mut Error = Fault(
        "Tool.EffectUnknown",
        "Phone outcome requires reconciliation",
    );
    Error.Unknown = Some(true);
    Error
}

#[derive(Clone, Default)]
pub(super) struct Slot(Arc<tokio::sync::Mutex<Option<Lease>>>);

struct Lease {
    Permit: Permit,
    PhoneId: String,
    ConnectionId: String,
    Owner: String,

    Page: Option<Page>,
}
struct Page {
    Visual: Option<Value>,
    Package: String,
    Business: Option<PhoneAction>,
    Viewed: bool,
    View: Observation,
}

pub(super) fn Paths(State: &Path, Identity: &str) -> PathBuf {
    State.join(format!("phone-{Identity}"))
}

impl From<Barrier> for DeviceFault {
    fn from(Value: Barrier) -> Self {
        match Value {
            Barrier::Busy => Busy(),
            Barrier::Protected => Protected(),
            Barrier::Denied => Deny(),
            Barrier::Pending => Unknown(),
            Barrier::Stale => Stale(),
        }
    }
}
fn Lock(Base: &Path, Suffix: &str) -> Outcome<File> {
    crate::Interaction::Lock(Base, Suffix).map_err(Into::into)
}
fn CheckStop(Base: &Path) -> Outcome<()> {
    crate::Interaction::CheckStop(Base).map_err(Into::into)
}

pub(super) fn Status(Base: &Path) -> PhoneState {
    if !matches!(Base.with_extension("hold").try_exists(), Ok(false)) {
        PhoneState::Human
    } else if let Ok(_Guard) = Lock(Base, "lock") {
        if CheckStop(Base).is_ok() {
            PhoneState::Connected
        } else {
            PhoneState::Human
        }
    } else {
        PhoneState::Busy
    }
}

pub(super) fn Connection(Base: &Path, Transport: &str) -> Outcome<String> {
    let Epoch = match std::fs::read_to_string(Base.with_extension("epoch")) {
        Ok(Value) => Uuid::parse_str(&Value).map_err(|_| Deny())?.to_string(),
        Err(E) if E.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(_) => return Err(Deny()),
    };
    Ok(format!("{Transport}/{Epoch}"))
}

pub use crate::Interaction::Handoff;
pub async fn Transfer(Name: &str, Action: Handoff) -> Result<()> {
    let State = StateHome()?;
    let Base = WithProfile(&State, |Record| {
        (
            Record
                .Phones
                .iter()
                .find(|Entry| Entry.Configuration.Name == Name)
                .map(|Entry| Paths(&State, &Entry.Identity)),
            false,
        )
    })?
    .ok_or_else(Invalid)?;
    Change(&Base, Action)
        .await
        .map_err(|Error| Failure::New(&Error.Code, Error.Message))
}

async fn Change(Base: &Path, Action: Handoff) -> Outcome<()> {
    let _Operator = Lock(Base, "operator")?;
    ChangeLocked(Base, Action, None, || async { Ok(()) }).await
}

fn Claim(Base: &Path, Request: &PhoneDispatch) -> Outcome<Lease> {
    Ok(Lease {
        Permit: Permit::Acquire(Base, LeaseTime)?,
        Owner: Request.Owner.clone(),
        PhoneId: Request.PhoneId.clone(),
        ConnectionId: Request.ConnectionId.clone(),

        Page: None,
    })
}

impl Slot {
    fn Expire(&self, Generation: u64, Base: PathBuf) {
        let Weak = Arc::downgrade(&self.0);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(200)).await;
                let Some(Shared) = Weak.upgrade() else { return };
                let mut Guard = Shared.lock().await;
                let Some(Held) = Guard
                    .as_ref()
                    .filter(|Held| Held.Permit.Generation == Generation)
                else {
                    return;
                };
                if !Held.Permit.Valid() || CheckStop(&Base).is_err() {
                    *Guard = None;
                    return;
                }
            }
        });
    }
    fn Apply(
        &self,
        Current: &mut Option<Lease>,
        Base: &Path,
        Request: &PhoneDispatch,
    ) -> Outcome<u64> {
        if Current.as_ref().is_some_and(|Held| !Held.Permit.Valid()) {
            *Current = None;
        }
        if Request.Phase == "Acquire" {
            if Current.is_some() {
                return Err(Busy());
            }
            let Acquired = Claim(Base, Request)?;
            let Id = Acquired.Permit.Generation;
            *Current = Some(Acquired);
            self.Expire(Id, Base.to_owned());
            return Ok(Id);
        }
        let Held = Current
            .as_mut()
            .filter(|Lease| {
                Lease.Owner == Request.Owner
                    && Lease.PhoneId == Request.PhoneId
                    && Lease.ConnectionId == Request.ConnectionId
                    && Some(Lease.Permit.Generation) == Request.Generation
            })
            .ok_or_else(Stale)?;
        let Id = Held.Permit.Generation;
        match Request.Phase.as_str() {
            "Release" => *Current = None,
            "Renew" => {
                CheckStop(Base)?;
                Held.Permit.Until = Instant::now() + LeaseTime;
            }
            "Execute" => CheckStop(Base)?,
            _ => return Err(Deny()),
        }
        Ok(Id)
    }
}

fn Fresh(Request: &PhoneDispatch) -> Outcome<()> {
    let Now = chrono::Utc::now().timestamp_millis() as u64;
    if Request.DeadlineMs <= Now || Request.DeadlineMs - Now > LeaseTime.as_millis() as u64 {
        return Err(Stale());
    }
    Ok(())
}

fn Resolve(State: &Path, Node: &str, Request: &PhoneDispatch) -> Outcome<Binding> {
    EnrollmentFor(State, Node, &Request.Registration)
        .filter(|Entry| {
            Entry
                .Configuration
                .Applications
                .iter()
                .any(|App| App.Package == Request.Package && App.Actions.contains(&Request.Action))
        })
        .ok_or_else(Deny)
}

fn EnrollmentFor(State: &Path, Node: &str, Registration: &str) -> Option<Binding> {
    BindingFor(State, Node, Registration).filter(|Entry| Entry.Configuration.Controlled())
}

// A directory fence can bind a passive inventory record. Executable calls
// must always go through EnrollmentFor and the dedicated-node check.
fn BindingFor(State: &Path, Node: &str, Registration: &str) -> Option<Binding> {
    WithProfile(State, |Profile| {
        (
            Profile
                .Phones
                .iter()
                .find(|Entry| {
                    Entry.Configuration.Device == Node && Entry.Registration == Registration
                })
                .cloned(),
            false,
        )
    })
    .ok()?
    .filter(|Entry| Entry.Check().is_ok())
}

pub(super) async fn Dispatch(
    State: &Path,
    Ledger: &Ledger,
    Node: &str,
    Tracker: &Connections,
    Call: ToolCall,
) -> DeviceReply {
    if !matches!(
        Call.Name.as_str(),
        "Phone" | "PhoneHandoff" | "PhoneDiscovery"
    ) {
        return Reply(Err(Deny()));
    }
    if Call.Name == "PhoneDiscovery" {
        return Reply(
            Discovery::Dispatch(State, Node, Tracker, &Call.Arguments)
                .await
                .map(|Data| Answer(&Call, Data)),
        );
    }
    if Call.Name == "PhoneHandoff" {
        return Reply(
            Operator::Dispatch(State, Node, Tracker, &Call.Arguments)
                .await
                .map(|View| Answer(&Call, json!(View))),
        );
    }
    if ValidateDocument("PhoneDispatch", &Call.Arguments).is_err() {
        return Reply(Err(Deny()));
    }
    let Ok(Args) = serde_json::from_value::<PhoneDispatch>(Call.Arguments.clone()) else {
        return Reply(Err(Deny()));
    };
    match Perform(State, Ledger, Node, Tracker, &Call, &Args).await {
        Ok(Reply) => Reply,
        Err(Fault) => Reply(Err(Fault)),
    }
}

async fn Perform(
    State: &Path,
    Ledger: &Ledger,
    Node: &str,
    Tracker: &Connections,
    Call: &ToolCall,
    Request: &PhoneDispatch,
) -> Outcome<DeviceReply> {
    Fresh(Request)?;
    let Binding = Resolve(State, Node, Request)?;
    if Business::Restricted(&Request.Action) && Binding.Configuration.RemoteHandoff != Some(true) {
        return Err(Deny());
    }
    let Base = Paths(State, &Binding.Identity);
    let Trust = Binding.Trust();
    if !Binding.Configuration.InputDriver.Implicit() && Request.BindingRevision.is_none() {
        return Err(Stale());
    }
    Operator::VerifyBinding(&Base, Request, &Trust)?;
    let Recheck = || {
        let Latest = Resolve(State, Node, Request)?;
        if Latest.Identity != Binding.Identity
            || Latest.Configuration.Target != Binding.Configuration.Target
            || Latest.Trust() != Trust
            || !crate::DeviceStateLock(&Tracker.Links)
                .get(&Request.Registration)
                .is_some_and(|Link| {
                    Link.Id == Request.ConnectionId && Link.Trust.as_ref() == Some(&Trust)
                })
        {
            return Err(Stale());
        }
        Operator::VerifyBinding(&Base, Request, &Trust)?;
        Fresh(Request)
    };
    let Link = crate::DeviceStateLock(&Tracker.Links)
        .get(&Request.Registration)
        .filter(|Link| Link.Id == Request.ConnectionId && Link.Trust.as_ref() == Some(&Trust))
        .cloned()
        .ok_or_else(Stale)?;
    let mut Current = Link.Slot.0.try_lock().map_err(|_| Busy())?;
    let mut TransportId = String::new();
    if Request.Phase != "Release" {
        CheckStop(&Base)?;
        let Verify = async {
            let Listing = Adb(&["devices", "-l"]).await.map_err(|_| Stale())?;
            let Observed = Probe(&Listing, &Binding.Configuration)
                .await
                .map_err(|_| Stale())?;
            if Observed.Identity != Binding.Identity
                || Connection(&Base, &Observed.Transport)? != Link.Transport
            {
                return Err(Stale());
            }
            Ok(Transport(&Listing, &Binding.Configuration.Target)
                .map_err(|_| Stale())?
                .to_owned())
        };
        TransportId = match Verify.await {
            Ok(Id) => Id,
            Err(Error) => {
                *Current = None;
                crate::DeviceStateLock(&Tracker.Links).retain(|_, Entry| Entry.Id != Link.Id);
                return Err(Error);
            }
        };
        Recheck()?;
    }
    let Generation = Link.Slot.Apply(&mut Current, &Base, Request)?;
    Operator::VerifyBinding(&Base, Request, &Trust)?;
    if Request.Phase == "Acquire" {
        // Recheck the operator epoch under the physical lock.
        let (Transport, _) = Link.Transport.rsplit_once('/').ok_or_else(Stale)?;
        if Connection(&Base, Transport)? != Link.Transport {
            *Current = None;
            return Err(Stale());
        }
    }
    if Request.Phase != "Execute" {
        let Control = PhoneControl {
            PhoneId: Request.PhoneId.clone(),
            ConnectionId: Request.ConnectionId.clone(),
            Generation,
            Operation: Request.Phase.clone(),
        };
        return Ok(Reply(Ok(Answer(Call, json!(Control)))));
    }
    let Op = Request
        .Operation
        .as_ref()
        .filter(|Op| {
            Op.PhoneId == Request.PhoneId
                && Op.ConnectionId == Request.ConnectionId
                && Op.Generation == Generation
                && Op.Package == Request.Package
                && Op.Action == Request.Action
        })
        .ok_or_else(Deny)?;
    let Selected = Binding
        .Configuration
        .Adapter
        .as_ref()
        .map(|Policies| Policies.For(&Op.Package))
        .transpose()
        .map_err(|_| Deny())?;
    let Component = if let Some(Adapter) = Selected {
        Adapter
            .Verify(&TransportId, &Op.Package)
            .await
            .map_err(|_| Protected())?;
        CheckStop(&Base)?;
        Recheck()?;
        format!("{}/.Bridge", Adapter.Bridge(&Op.Package))
    } else {
        TestBridge.to_string()
    };
    let Controls = Selected.and_then(|A| A.Controls.as_ref());
    let Guard = Interrupt::Guard {
        Base: &Base,
        Registration: &Request.Registration,
        Policy: Controls,
    };
    let Held = Current.as_mut().ok_or_else(Stale)?;
    if Op.Action == PhoneAction::Observe {
        Held.Page = None;
        let Result = if Op.Locate.is_some() {
            Visual::Read(&TransportId, &Component, Op, Held, &Guard).await?
        } else {
            let Page = Observe(&TransportId, &Component, Op, Held, &Guard).await?;
            json!({"Applied":false,"Verified":true,"Observation":Page})
        };
        if let Err(Error) = CheckStop(&Base).and_then(|()| Recheck()) {
            Held.Page = None;
            return Err(Error);
        }
        return Ok(Reply(Ok(Answer(Call, Result))));
    }
    if Op.Action != PhoneAction::Screenshot
        && Ledger.Recorded(&Call.Id).map_err(|_| Unknown())?.is_some()
    {
        // Recall is the only way to fetch an earlier receipt. Never consume a
        // fresh observation or attribute an old success to a different request.
        return Err(Stale());
    }
    let Page = Held.Page.take();
    let Until = Page
        .as_ref()
        .filter(|_| Op.ObservationId.is_some())
        .map(|P| P.View.Until);
    let Transaction = matches!(Op.Action, PhoneAction::Checkout | PhoneAction::Bill);
    let _Operator = Transaction.then(|| Lock(&Base, "operator")).transpose()?;
    let mut Command;
    let Issue: Input::Issue<'_> = if let Some(Kind) = Input::Kind::For(Op, Page.as_ref()) {
        Input::Prepare(
            Binding.Configuration.InputDriver.Driver(),
            Input::Endpoint {
                Transport: &TransportId,
                Component: &Component,
                Guard: &Guard,
            },
            Kind,
            Op,
            Page.as_ref(),
        )?
    } else {
        Command = CommandFor(Op, Page)?;
        if let Some(Policy) = Controls {
            Policy
                .Prepare(&Op.Package, &mut Command)
                .map_err(|_| Deny())?;
        }
        Guard.Prepare(&mut Command);
        if Op.Action == PhoneAction::Screenshot {
            let Frame = Guard.Read(&TransportId, &Component, &Command).await?;
            if Frame == "Stale" {
                return Err(Stale());
            }
            let Pixels = Frame["Pixels"].as_str().ok_or_else(Protected)?;
            let Result = json!({"Applied":false,"Verified":true,"Pixels":Pixels});
            ValidateDocument("PhoneExecution", &Result).map_err(|_| Protected())?;
            CheckStop(&Base)?;
            Recheck()?;
            return Ok(Reply(Ok(Answer(Call, Result))));
        }
        Box::pin(async {
            let Result = if Transaction {
                Business::Pause(&Base, Op, &Request.Registration, &TransportId, &Command).await
            } else {
                InvokeBridge(&TransportId, &Component, &Command)
                    .await
                    .and_then(|Reply| Guard.Inspect(Reply))
            };
            Input::Delivery::FromBridge(Result)
        })
    };
    IssueOnce(
        &Base,
        Ledger,
        Call,
        || {
            Recheck()?;
            if !Held.Permit.Valid() || Until.is_some_and(|Deadline| Deadline <= Instant::now()) {
                return Err(Stale());
            }
            Ok(())
        },
        Issue,
    )
    .await
}

async fn IssueOnce(
    Base: &Path,
    Ledger: &Ledger,
    Call: &ToolCall,
    Recheck: impl FnOnce() -> Outcome<()>,
    Issue: Input::Issue<'_>,
) -> Outcome<DeviceReply> {
    CheckStop(Base)?;
    let Pending = Pending::Begin(Base, &Call.Id)?;
    if let Entry::Known(Prior) = Ledger.Begin(&Call.Id).map_err(|_| Unknown())? {
        Pending.Finish()?;
        return Ok(*Prior);
    }
    let Response = match Recheck() {
        Err(Error) => Reply(Err(Error)),
        Ok(()) if !matches!(Base.with_extension("hold").try_exists(), Ok(false)) => {
            Reply(Err(Protected()))
        }
        Ok(()) => match Issue.await {
            Input::Delivery::Verified => {
                Reply(Ok(Answer(Call, json!({"Applied":true,"Verified":true}))))
            }
            Input::Delivery::Stale => Reply(Err(Stale())),
            Input::Delivery::Protected => Reply(Err(Protected())),
            Input::Delivery::Loading => Reply(Err(Interrupt::Loading())),
            Input::Delivery::Verification => Reply(Err(Interrupt::Verification())),
            Input::Delivery::Unconfirmed => return Err(Unknown()),
        },
    };
    Ledger.Finish(&Call.Id, &Response).map_err(|_| Unknown())?;
    Pending.Finish()?;
    Ok(Response)
}

const TestBridge: &str = "org.armillary.bridge/.Bridge";

async fn Bridge(Transport: &str, Command: &Value) -> Outcome<Value> {
    InvokeBridge(Transport, TestBridge, Command).await
}

async fn InvokeBridge(Transport: &str, Component: &str, Command: &Value) -> Outcome<Value> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let Payload = hex::encode(Command.to_string().as_bytes());
    let Text = Adb(&[
        "-t",
        Transport,
        "shell",
        "am",
        "instrument",
        "-w",
        "-e",
        "Request",
        &Payload,
        Component,
    ])
    .await
    .map_err(|_| Unknown())?;
    let mut Lines = Text
        .lines()
        .filter_map(|L| L.strip_prefix("INSTRUMENTATION_RESULT: Reply="));
    let Data = Lines.next().ok_or_else(Unknown)?;
    if Lines.next().is_some() || !Text.lines().any(|L| L == "INSTRUMENTATION_CODE: -1") {
        return Err(Unknown());
    }
    serde_json::from_slice(&STANDARD.decode(Data).map_err(|_| Unknown())?).map_err(|_| Unknown())
}

#[cfg(test)]
mod Tests;
