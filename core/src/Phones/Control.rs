//! The physical lock is shared by all Host connections on the node. Only
//! isolated enrollments with a checked application can invoke a bridge.
mod Business;
mod Channel;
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
pub(super) struct Slot {
    Lease: Arc<tokio::sync::Mutex<Option<Lease>>>,
    Action: Arc<std::sync::Mutex<Option<ActiveAction>>>,
}

struct ActiveAction {
    Version: String,
    Cancel: tokio::sync::oneshot::Sender<()>,
}

struct Lease {
    Channel: Channel::Session,
    Screen: Input::Connected,
    Permit: Permit,
    PhoneId: String,
    ConnectionId: String,
    Owner: String,
    _Expiry: Option<tokio::sync::oneshot::Sender<()>>,
    Page: Option<Page>,
    Proofs: Adapter::Proofs,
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
    let Idle = Lock(Base, "lock");
    match (crate::Interaction::CheckStop(Base), Idle) {
        (Ok(()), Ok(_)) => PhoneState::Connected,
        (Err(Barrier::Protected), _) | (_, Ok(_)) => PhoneState::Human,
        _ => PhoneState::Busy,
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
        Channel: Default::default(),
        Screen: Input::Connected::Default(),
        Permit: Permit::Acquire(Base, LeaseTime)?,
        Owner: Request.Owner.clone(),
        PhoneId: Request.PhoneId.clone(),
        ConnectionId: Request.ConnectionId.clone(),
        _Expiry: None,
        Page: None,
        Proofs: Default::default(),
    })
}

impl Slot {
    // The operator cannot wait for the lease mutex held by a running input.
    // Each cancellation sender is valid only while its own receiver is alive.
    fn ActionVersion(&self) -> Option<String> {
        crate::DeviceStateLock(&self.Action)
            .as_ref()
            .filter(|Action| !Action.Cancel.is_closed())
            .map(|Action| Action.Version.clone())
    }

    fn StopAction(&self, Version: &str) -> Outcome<()> {
        let mut Current = crate::DeviceStateLock(&self.Action);
        if Current
            .as_ref()
            .is_none_or(|Action| Action.Version != Version)
        {
            return Err(Stale());
        }
        Current
            .take()
            .ok_or_else(Stale)?
            .Cancel
            .send(())
            .map_err(|_| Stale())
    }

    async fn RunAction(&self, Issue: Input::Issue<'_>) -> Input::Delivery {
        let (Cancel, Stopped) = tokio::sync::oneshot::channel();
        *crate::DeviceStateLock(&self.Action) = Some(ActiveAction {
            Version: hex::encode(sha2::Sha256::digest(Uuid::new_v4().as_bytes())),
            Cancel,
        });
        tokio::select! {
            biased;
            _ = Stopped => Input::Delivery::Unconfirmed,
            Result = Issue => Result,
        }
    }

    fn Expire(&self, Lease: &mut Lease, Base: &Path) {
        let (Cancel, mut Released) = tokio::sync::oneshot::channel();
        Lease._Expiry = Some(Cancel);
        let Permit = &Lease.Permit;
        let Weak = Arc::downgrade(&self.Lease);
        let mut Stop = Permit.Subscribe(Base);
        let mut Deadline = Permit.Until;
        let Generation = Permit.Generation;
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _=&mut Released=>return,
                    _=Stop.changed()=>{},
                    _=tokio::time::sleep_until(Deadline)=>{},
                }
                let Some(Shared) = Weak.upgrade() else { return };
                let mut Guard = Shared.lock().await;
                let Some(Held) = Guard.as_ref().filter(|H| H.Permit.Generation == Generation)
                else {
                    return;
                };
                if Stop.has_changed().is_err() || !Held.Permit.Valid() {
                    *Guard = None;
                    return;
                }
                Deadline = Held.Permit.Until;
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
            let mut Acquired = Claim(Base, Request)?;
            let Id = Acquired.Permit.Generation;
            self.Expire(&mut Acquired, Base);
            *Current = Some(Acquired);
            return Ok(Id);
        }
        let Held = Current
            .as_mut()
            .filter(|Lease| {
                Lease.Owner == Request.Owner
                    && ArmillaryKernel::Screen::MatchesLease(
                        Request,
                        &Lease.PhoneId,
                        &Lease.ConnectionId,
                        Lease.Permit.Generation,
                    )
            })
            .ok_or_else(Stale)?;
        let Id = Held.Permit.Generation;
        match Request.Phase.as_str() {
            "Release" => *Current = None,
            "Renew" | "Execute" => {
                CheckStop(Base)?;
                if Request.Phase == "Renew" {
                    Held.Permit.Until = Instant::now() + LeaseTime;
                }
            }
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
    if Call.Name == "ScreenInventory" {
        return Reply(
            Input::Inventory(State, Node, &Call.Arguments)
                .await
                .map(|Data| Answer(&Call, Data)),
        );
    }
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

async fn VerifyTransport(Binding: &Binding, Base: &Path, Expected: &str) -> Outcome<String> {
    let Listing = Adb(&["devices", "-l"]).await.map_err(|_| Stale())?;
    let Observed = Probe(&Listing, &Binding.Configuration)
        .await
        .map_err(|_| Stale())?;
    if Observed.Identity != Binding.Identity || Connection(Base, &Observed.Transport)? != Expected {
        return Err(Stale());
    }
    Ok(Transport(&Listing, &Binding.Configuration.Target)
        .map_err(|_| Stale())?
        .to_owned())
}
fn Payload(Request: &PhoneDispatch) -> Outcome<Option<&PhoneOperation>> {
    let (Target, Connection, Generation, Op) = match (&Request.Operation, &Request.Step) {
        (Some(O), None) if O.Package == Request.Package && O.Action == Request.Action => {
            (&O.PhoneId, &O.ConnectionId, O.Generation, Some(O))
        }
        (None, Some(S)) if Request.Screen.is_some() => {
            use ArmillaryKernel::Screen;
            Screen::Validate(S).map_err(|_| Deny())?;
            if Screen::Permission(&S.Action).as_ref() != Some(&Request.Action)
                || matches!(&S.Action,ArmillaryProtocol::ScreenAction::Open(A) if A.Application!=Request.Package)
            {
                return Err(Deny());
            }
            (&S.TargetId, &S.ConnectionId, S.Generation, None)
        }
        _ => return Err(Deny()),
    };
    if !ArmillaryKernel::Screen::MatchesLease(Request, Target, Connection, Generation) {
        return Err(Stale());
    }
    Ok(Op)
}
// Each phase consumes this check once, under the physical lease. For writes
// IssueOnce invokes it after the pending record is durable.
fn VerifyCurrent(
    State: &Path,
    Node: &str,
    Request: &PhoneDispatch,
    Tracker: &Connections,
    Binding: &Binding,
    Base: &Path,
    Trust: &str,
) -> Outcome<()> {
    // Trust covers the applications and their grants. Compare the snapshot
    // after asynchronous work without walking the same permissions twice.
    let Latest = EnrollmentFor(State, Node, &Request.Registration).ok_or_else(Stale)?;
    if Latest.Identity != Binding.Identity
        || Latest.Configuration.Target != Binding.Configuration.Target
        || Latest.Trust() != Trust
        || !crate::DeviceStateLock(&Tracker.Links)
            .get(&Request.Registration)
            .is_some_and(|L| L.Id == Request.ConnectionId && L.Trust.as_deref() == Some(Trust))
    {
        return Err(Stale());
    }
    Operator::VerifyBinding(Base, Request, Trust)?;
    Fresh(Request)
}

async fn Perform(
    State: &Path,
    Ledger: &Ledger,
    Node: &str,
    Tracker: &Connections,
    Call: &ToolCall,
    Request: &PhoneDispatch,
) -> Outcome<DeviceReply> {
    let Binding = Resolve(State, Node, Request)?;
    if Business::Restricted(&Request.Action) && Binding.Configuration.RemoteHandoff != Some(true) {
        return Err(Deny());
    }
    let Base = Paths(State, &Binding.Identity);
    let Trust = Binding.Trust();
    if !Binding.Configuration.InputDriver.Implicit() && Request.BindingRevision.is_none() {
        return Err(Stale());
    }
    let Recheck = || VerifyCurrent(State, Node, Request, Tracker, &Binding, &Base, &Trust);
    let Link = crate::DeviceStateLock(&Tracker.Links)
        .get(&Request.Registration)
        .cloned()
        .ok_or_else(Stale)?;
    let mut Current = Link.Slot.Lease.try_lock().map_err(|_| Busy())?;
    // Acquire the physical fence before probing the transport. The operator
    // cannot advance the connection epoch while this fence is held.
    let Generation = Link.Slot.Apply(&mut Current, &Base, Request)?;
    let mut TransportId = String::new();
    if Request.Phase != "Release" {
        TransportId = match VerifyTransport(&Binding, &Base, &Link.Transport).await {
            Ok(Id) => Id,
            Err(Error) => {
                *Current = None;
                crate::DeviceStateLock(&Tracker.Links).retain(|_, Entry| Entry.Id != Link.Id);
                return Err(Error);
            }
        };
    }
    let Writing = Request.Phase == "Execute" && Request.Action != PhoneAction::Observe;
    if !Writing
        && Request.Phase != "Release"
        && let Err(Error) = Recheck()
    {
        *Current = None;
        return Err(Error);
    }
    if Request.Phase == "Acquire" {
        let Held = Current.as_ref().ok_or_else(Stale)?;
        let Session = Input::Connected::Open(
            &Binding,
            Request,
            &Held.Permit,
            &Base,
            &TransportId,
            &Tracker.Runs,
        )
        .await;
        match Session {
            Ok(Screen) => Current.as_mut().ok_or_else(Stale)?.Screen = Screen,
            Err(Error) => {
                *Current = None;
                return Err(Error);
            }
        }
    }
    if Request.Phase != "Execute" {
        let Control = PhoneControl {
            Equipment: Current.as_ref().and_then(|L| L.Screen.Catalog.clone()),
            PhoneId: Request.PhoneId.clone(),
            ConnectionId: Request.ConnectionId.clone(),
            Generation,
            Operation: Request.Phase.clone(),
        };
        return Ok(Reply(Ok(Answer(Call, json!(Control)))));
    }
    let Held = Current.as_mut().ok_or_else(Stale)?;
    if Held.Screen.Config != Request.Screen {
        return Err(Fault(
            "Phone.Denied",
            "Screen target configuration changed. Start another run.",
        ));
    }
    let Legacy = Payload(Request)?;
    let Selected = Binding
        .Configuration
        .Adapter
        .as_ref()
        .map(|Policies| Policies.For(&Request.Package))
        .transpose()
        .map_err(|_| Deny())?;
    let Component = if let Some(Adapter) = Selected {
        Adapter
            .Verify(&TransportId, &Request.Package, &mut Held.Proofs)
            .await
            .map_err(|_| Channel::Blocked("Blocked.Identity"))?;
        format!("{}/.Bridge", Adapter.Bridge(&Request.Package))
    } else {
        TestBridge.to_string()
    };
    let Controls = Selected.and_then(|A| A.Controls.as_ref());
    let Guard = Interrupt::Guard {
        Channel: Held.Channel.clone(),
        CallId: &Call.Id,
        Base: &Base,
        Registration: &Request.Registration,
        Policy: Controls,
    };

    Held.Screen.Admit(&Request.Action, Legacy)?;
    if Request.Action == PhoneAction::Observe {
        let Op = Legacy.ok_or_else(Deny)?;
        Held.Page = None;
        Held.Screen.Frame = None;
        let Result = if Op.Locate.is_some() || Op.Screen == Some(true) {
            Visual::Read(&TransportId, &Component, Op, Held, &Guard).await?
        } else {
            let Page = Observe(&TransportId, &Component, Op, Held, &Guard).await?;
            json!({"Applied":false,"Verified":true,"Observation":Page})
        };
        if crate::Interaction::Interrupted(&Base) {
            Held.Page = None;
            return Err(Protected());
        }
        return Ok(Reply(Ok(Answer(Call, Result))));
    }
    if Ledger.Recorded(&Call.Id).map_err(|_| Unknown())?.is_some() {
        // Recall is the only way to fetch an earlier receipt. Never consume a
        // fresh observation or attribute an old success to a different request.
        return Err(Stale());
    }
    let Page = Held.Page.take();
    let Until = Page
        .as_ref()
        .filter(|_| Request.Step.is_some() || Legacy.is_some_and(|Op| Op.ObservationId.is_some()))
        .map(|P| P.View.Until);
    let Transaction = matches!(Request.Action, PhoneAction::Checkout | PhoneAction::Bill);
    let _Operator = Transaction.then(|| Lock(&Base, "operator")).transpose()?;
    let mut Command;
    let Issue: Input::Issue<'_> = if Request.Step.is_some() || Input::Ordinary(&Request.Action) {
        Held.Screen.Prepare(
            Input::Endpoint {
                Transport: &TransportId,
                Component: &Component,
                Guard: &Guard,
            },
            match &Request.Step {
                Some(S) => Input::Write::Step(&Request.Package, S),
                None => Input::Write::Legacy(Legacy.ok_or_else(Deny)?),
            },
            Page.as_ref(),
        )?
    } else {
        let Op = Legacy.ok_or_else(Deny)?;
        Command = CommandFor(Op, Page)?;
        if let Some(Policy) = Controls {
            Policy
                .Prepare(&Request.Package, &mut Command)
                .map_err(|_| Deny())?;
        }
        Guard.Prepare(&mut Command);
        Box::pin(async {
            let Result = if Transaction {
                Business::Pause(&Base, Op, &Request.Registration, &TransportId, &Command).await
            } else {
                Guard.Invoke(&TransportId, &Component, &Command).await
            };
            Input::Delivery::FromBridge(Result)
        })
    };
    let Outcome = IssueOnce(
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
        Box::pin(Link.Slot.RunAction(Issue)),
    )
    .await;
    if Outcome
        .as_ref()
        .is_err_and(|Fault| Fault.Unknown == Some(true))
    {
        // Drop the physical owner before an operator can see a review receipt.
        // IssueOnce keeps the unresolved ledger entry and its durable fence.
        *Current = None;
    }
    Outcome
}

async fn IssueOnce(
    Base: &Path,
    Ledger: &Ledger,
    Call: &ToolCall,
    Recheck: impl FnOnce() -> Outcome<()>,
    Issue: Input::Issue<'_>,
) -> Outcome<DeviceReply> {
    let Pending = Pending::Begin(Base, &Call.Id)?;
    if let Entry::Known(Prior) = Ledger.Begin(&Call.Id).map_err(|_| Unknown())? {
        Pending.Finish()?;
        return Ok(*Prior);
    }
    let Response = match Recheck() {
        Err(Error) => Reply(Err(Error)),
        Ok(()) if crate::Interaction::Interrupted(Base) => {
            Reply(Err(Channel::Blocked("Blocked.Interrupted")))
        }
        Ok(()) => match Issue.await {
            Input::Delivery::Verified => {
                Reply(Ok(Answer(Call, json!({"Applied":true,"Verified":true}))))
            }
            Input::Delivery::Stale => Reply(Err(Stale())),
            Input::Delivery::Protected => Reply(Err(Protected())),
            Input::Delivery::Refused(Error) => Reply(Err(Error)),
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

fn BridgeTimeout(Command: &Value) -> Duration {
    let Limit = Duration::from_secs(LimitPhoneProbeSeconds);
    if Command["Paste"] == true || Command["Action"] == "Calibrate" {
        Limit * 2
    } else {
        Limit
    }
}

async fn InvokeBridge(Transport: &str, Component: &str, Command: &Value) -> Outcome<Value> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let Payload = hex::encode(Command.to_string().as_bytes());
    // A private clipboard window has to return focus and then clear its
    // own item. Both transitions are checked inside one bounded invocation.
    let Limit = BridgeTimeout(Command);
    let Text = AdbWithin(
        &[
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
        ],
        Limit,
    )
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
