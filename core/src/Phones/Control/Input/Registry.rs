//! This is the only assembly point. A node can offer a driver only for
//! locally approved receivers. Offers contain no USB path or serial number.
use super::Picture::{Picture, Tree};
use super::*;
use crate::Screens::{
    Capabilities, Discovery, Equipment, InputBackend, Missing, Offer, PictureSource, Registry,
    TargetExtras,
};
use ArmillaryKernel::Screen::{Control, LoopPolicy};
use ArmillaryProtocol::{ScreenCatalog, ScreenConfiguration, ScreenProbe};

pub(super) struct Query {
    pub Marker: Option<(u32, u8)>,
    pub Display: Controls::Display,
    pub Index: usize,
    pub Transport: String,
    pub Number: u64,
    pub Rotation: u16,
}
pub(super) type Source = &'static dyn PictureSource<Binding, Query, Image = Value>;
type Backend = &'static dyn InputBackend<Binding, Session = Box<dyn Driver>>;
pub(super) enum Attachment {
    Point(Value),
    Provider(Method, &'static dyn Driver),
}
type Extra =
    &'static dyn TargetExtras<Binding, Value, Answer = Option<Attachment>, Error = Missing>;
type Drivers = Registry<Source, Backend, Extra>;
pub(super) fn Builtins() -> Drivers {
    Registry {
        Sources: vec![&Picture],
        Inputs: vec![&Android::Bridge, &Accessory::Factory],
        Extras: vec![&Tree, &Paste::Paste, &Touch::Sensor, &Launcher::Launcher],
    }
}

pub(super) fn Registered(Name: &str) -> bool {
    Builtins().Inputs.iter().any(|Driver| Driver.Id() == Name)
}
fn Approved(B: &Binding) -> Drivers {
    let mut Drivers = Builtins();
    Drivers
        .Inputs
        .retain(|Driver| B.Configuration.InputDriver.Allows(Driver.Id()));
    Drivers
}

pub(super) fn HasDisplay(Binding: &Binding, Required: &[PhoneAction]) -> bool {
    let Config = &Binding.Configuration;
    Config.Applications.iter().any(|App| {
        Required.iter().all(|Action| App.Actions.contains(Action))
            && Config
                .Adapter
                .as_ref()
                .and_then(|A| A.For(&App.Package).ok())
                .and_then(|A| A.Controls.as_ref())
                .is_some_and(|C| C.Display.is_some())
    })
}
pub(super) fn Item(Binding: &Binding, Title: &str, Capabilities: Capabilities) -> Offer {
    Offer {
        Endpoint: Binding.Registration.clone(),
        Title: Title.into(),
        Capabilities,
        Parameters: vec![],
    }
}

type Counter = Arc<std::sync::Mutex<Control>>;
#[derive(Default)]
pub(in crate::Phones) struct Runs(std::sync::Mutex<HashMap<(String, String), Counter>>);
impl Runs {
    fn Get(&self, Request: &PhoneDispatch, Policy: LoopPolicy) -> Outcome<Counter> {
        let Now = std::time::Instant::now();
        let mut Book = self.0.lock().map_err(|_| Deny())?;
        let Key = (Request.PhoneId.clone(), Request.Owner.clone());
        Book.retain(|Id, Value| {
            *Id == Key
                || Arc::strong_count(Value) > 1
                || Value.lock().is_ok_and(|C| C.Deadline() + LeaseTime > Now)
        });
        let Counter = Book
            .entry(Key)
            .or_insert_with(|| Arc::new(std::sync::Mutex::new(Control::New(Policy.clone(), Now))));
        Counter
            .lock()
            .map_err(|_| Deny())?
            .Check(&Policy, Now)
            .map_err(Limit)?;
        Ok(Counter.clone())
    }
}
pub(super) fn Limit(Why: ArmillaryKernel::Screen::Refusal) -> DeviceFault {
    Fault(
        "Phone.Denied",
        match Why {
            ArmillaryKernel::Screen::Refusal::Changed => {
                "Screen target configuration changed. Start a new run."
            }
            _ => "Screen loop limit reached. Start a new run.",
        },
    )
}
pub(in crate::Phones::Control) struct Connected {
    pub(super) Source: Source,
    pub(in crate::Phones::Control) Mapping: std::sync::Arc<Calibration::Cache>,
    pub(super) Input: Option<Box<dyn Driver>>,
    pub(super) Limits: Option<Counter>,
    Providers: Vec<(Method, &'static dyn Driver)>,
    Extras: Vec<Extra>,
    _Monitors: Vec<tokio::sync::oneshot::Sender<()>>,
    pub Config: Option<ScreenConfiguration>,
    pub(super) Number: u64,
    pub(super) Equipment: Option<Equipment>,
    pub(in crate::Phones::Control) Frame: Option<ArmillaryProtocol::ScreenFrame>,
    pub Catalog: Option<ScreenCatalog>,
}
impl Connected {
    pub fn Default() -> Self {
        Self {
            Source: &Picture,
            Input: Some(Box::new(Android::Bridge)),
            Limits: None,
            Extras: vec![&Tree],
            _Monitors: vec![],
            Number: 0,
            Mapping: Default::default(),
            Providers: Vec::new(),
            Config: None,
            Equipment: Some(Equipment {
                Input: Android::Declaration(),
                ..Default::default()
            }),
            Frame: None,
            Catalog: None,
        }
    }
    pub async fn Open(
        B: &Binding,
        Request: &PhoneDispatch,
        Permit: &Permit,
        Base: &Path,
        Transport: &str,
        Book: &Runs,
    ) -> Outcome<Self> {
        let Some(Config) = &Request.Screen else {
            if !B.Configuration.InputDriver.Allows(Android::Bridge.Id()) {
                return Err(Unavailable("Configuration"));
            }
            return Ok(Self::Default());
        };
        if Config.TargetId != Request.PhoneId
            || Config.BindingRevision != Request.BindingRevision.map_or(1, |N| N)
            || Config.Revision == 0
        {
            return Err(Stale());
        }
        let Registry = Approved(B);
        let mut Listing = Registry.Scan(B).await.map_err(|_| Deny())?;
        // An active lease only advertises the selected components.
        Listing.Catalog.Items.retain(|Entry| {
            let Selected = |C: &ArmillaryProtocol::ScreenComponent| {
                Entry.Driver == C.Driver && Entry.Endpoint == C.Endpoint
            };
            match Entry.Role {
                ArmillaryProtocol::ScreenRole::Source => Selected(&Config.Source),
                ArmillaryProtocol::ScreenRole::Input => Selected(&Config.Input),
                ArmillaryProtocol::ScreenRole::Extra => Config.Extras.iter().any(Selected),
            }
        });
        let Selected = Registry
            .Compose::<Binding>(&Listing.Catalog, Config)
            .map_err(|_| Stale())?;
        let mut Monitors = Vec::new();
        for (Extra, Choice) in Selected.Extras.iter().zip(&Config.Extras) {
            if let Some(Stop) = Extra
                .Monitor(Choice, Transport, Base)
                .await
                .map_err(|_| Unavailable("Extra"))?
            {
                Monitors.push(Stop);
            }
        }
        let mut Policy = LoopPolicy::Read(&Config.Input).map_err(|_| Deny())?;
        Policy.Revision = Config.Revision;
        let Limits = Book.Get(Request, Policy.clone())?;
        let Input = if Policy.Preview() {
            None
        } else {
            Some(
                Selected
                    .Input
                    .Open(
                        B,
                        &Config.Input,
                        crate::Screens::Ownership::Retain(Permit, Base).map_err(|_| Deny())?,
                    )
                    .await
                    .map_err(|_| Unavailable("Input"))?,
            )
        };
        Ok(Self {
            Limits: Some(Limits),
            Source: *Selected.Source,
            _Monitors: Monitors,
            Input,
            Extras: Selected.Extras.into_iter().copied().collect(),
            Config: Some(Config.clone()),
            Equipment: Some(Listing.Equipment(Config).map_err(|_| Stale())?),
            Frame: None,
            Catalog: Some(Listing.Catalog),
            Number: 0,
            Mapping: Default::default(),
            Providers: Vec::new(),
        })
    }
    // All writes pass here, including old control-tree tools and launch.
    // A preview must never open a driver, paste text or enter calibration.
    pub(in crate::Phones::Control) fn Admit(
        &mut self,
        Action: &PhoneAction,
        Legacy: Option<&PhoneOperation>,
    ) -> Outcome<()> {
        let Some(Counter) = &self.Limits else {
            return Ok(());
        };
        let mut C = Counter.lock().map_err(|_| Deny())?;
        let Now = std::time::Instant::now();
        if matches!(Action, PhoneAction::Observe) {
            return C.Check(C.Policy(), Now).map_err(Limit);
        }
        if C.Policy().Preview() || self.Input.is_none() {
            return Err(Deny());
        }
        // Visual actions are charged once the final sequence is available.
        if Legacy.is_none_or(|Op| {
            self.Frame.is_some() && (Op.Gesture.is_some() || Op.Action == PhoneAction::Key)
        }) {
            return Ok(());
        }
        C.Charge(Now, Duration::ZERO, false).map_err(Limit)
    }
    pub async fn Sample(
        &mut self,
        Display: &Controls::Display,
        Index: usize,
        Transport: &str,
        Rotation: u16,
    ) -> Outcome<Value> {
        self.Number = self.Number.checked_add(1).ok_or_else(Stale)?;
        let Frame = self
            .Source
            .Sample(
                self.Config.as_ref().map(|C| &C.Source),
                Query {
                    Marker: None,
                    Display: Display.clone(),
                    Index,
                    Transport: Transport.into(),
                    Number: self.Number,
                    Rotation,
                },
            )
            .await
            .map_err(|_| Unavailable("Picture"))?;
        if Frame.Number != self.Number || Frame.Rotation != Rotation {
            return Err(Stale());
        }
        Ok(Frame.Picture)
    }
    pub(super) fn Provider(&self, Action: Method) -> Option<&'static dyn Driver> {
        self.Providers
            .iter()
            .find(|(Kind, _)| *Kind == Action)
            .map(|(_, Driver)| *Driver)
    }
    pub async fn ControlPoint(&mut self, Observation: &Value) -> Outcome<Option<Value>> {
        self.Providers.clear();
        let mut Found = None;
        for (Index, Provider) in self.Extras.iter().enumerate() {
            let Choice = self.Config.as_ref().and_then(|C| C.Extras.get(Index));
            let Attachment = Provider
                .Read(Choice, Observation.clone())
                .await
                .map_err(|_| Unavailable("Extra"))?;
            let Duplicate = match Attachment {
                Some(Attachment::Point(P)) => Found.replace(P).is_some(),
                Some(Attachment::Provider(Kind, Driver)) => {
                    if self.Provider(Kind).is_some() {
                        return Err(Stale());
                    }
                    self.Providers.push((Kind, Driver));
                    false
                }
                None => false,
            };
            if Duplicate {
                return Err(Stale());
            }
        }
        Ok(Found)
    }
}
fn Unavailable(Capability: &str) -> DeviceFault {
    Fault(
        "Phone.Denied",
        format!("Unavailable screen capability: {Capability}"),
    )
}
pub(in crate::Phones::Control) async fn Inventory(
    State: &Path,
    Node: &str,
    Data: &Value,
) -> Outcome<Value> {
    ValidateDocument("ScreenProbe", Data).map_err(|_| Deny())?;
    let Probe: ScreenProbe = serde_json::from_value(Data.clone()).map_err(|_| Deny())?;
    if Probe.Device != Node || Probe.DeadlineMs <= chrono::Utc::now().timestamp_millis() as u64 {
        return Err(Stale());
    }
    let B = EnrollmentFor(State, Node, &Probe.Registration).ok_or_else(Deny)?;
    let Listing = Adb(&["devices", "-l"]).await.map_err(|_| Stale())?;
    if super::super::super::Probe(&Listing, &B.Configuration)
        .await
        .map_err(|_| Stale())?
        .Identity
        != B.Identity
    {
        return Err(Stale());
    }
    let mut Catalog: ScreenCatalog = Approved(&B).Scan(&B).await.map_err(|_| Deny())?.Catalog;
    Calibration::Describe(&Paths(State, &B.Identity), &B.Registration, &mut Catalog);
    Ok(json!(Catalog))
}

#[cfg(test)]
mod Tests {
    use super::*;
    use crate::Screens::{Method, Positioning};
    use ArmillaryProtocol::ScreenAction;

    #[test]
    fn ReacquisitionCannotRestartTheCounter() {
        let Book = Runs::default();
        let mut Request = super::super::super::Tests::Request();
        let mut Policy = LoopPolicy {
            Mode: ArmillaryProtocol::ScreenMode::Drive,
            Steps: 2,
            Time: Duration::from_secs(30),
            Revision: 1,
        };
        for _ in 0..2 {
            let C = Book.Get(&Request, Policy.clone()).unwrap();
            C.lock()
                .unwrap()
                .Charge(std::time::Instant::now(), Duration::ZERO, false)
                .unwrap();
            Request.ConnectionId = Uuid::new_v4().to_string();
        }
        assert!(Book.Get(&Request, Policy.clone()).is_err());
        Policy.Revision += 1;
        assert!(Book.Get(&Request, Policy.clone()).is_err());
        Request.Owner = "new-run".into();
        assert!(Book.Get(&Request, Policy).is_ok());
    }
    #[tokio::test]
    async fn AllRegisteredInputsMatchDeclarationAndRespectTheLease() {
        let Binding:Binding=serde_json::from_value(json!({
            "Registration":Uuid::new_v4().to_string(),"Identity":"fixture",
            "Configuration":{"Device":"lab","Name":"Lab","Target":"demo","Isolated":true,"Kind":"Emulator",
                "Applications":[{"Package":Lab,"Actions":["Observe","Tap"]}]}
        })).unwrap();
        let Home = tempfile::tempdir().unwrap();
        let Base = Paths(Home.path(), "lease");
        let Permit = Permit::Acquire(&Base, LeaseTime).unwrap();
        Change(&Base, Handoff::Pause).await.unwrap();
        let Drivers = Builtins();
        assert!(!Drivers.Inputs.is_empty());
        for Factory in Drivers.Inputs {
            let (Input, _Session) = Factory.Fixture();
            let Equipment = Equipment {
                Input: Input.clone(),
                ..Default::default()
            };
            let Plan = |Action: Value| {
                let Action: ScreenAction = serde_json::from_value(Action).unwrap();
                Equipment.Plan(&Action)
            };
            let Point = json!({"X":2,"Y":3});
            let Contacts = |N| {
                Plan(
                    json!({"Kind":"Touch","DurationMs":80,"Contacts":vec![json!({"Start":Point});N]}),
                )
            };
            assert_eq!(
                Contacts(usize::from(Input.Contacts) + 1),
                Err(Missing::Touch)
            );
            if Input.Contacts > 0 {
                let Expected = if Input.CalibrationPending {
                    Err(Missing::Calibration)
                } else {
                    Ok(Method::Position(Positioning::Touch))
                };
                assert_eq!(Contacts(Input.Contacts.into()), Expected);
            }
            let mut Data = json!(Binding);
            Data["Configuration"]["InputDriver"] = json!(Factory.Id());
            let Pinned: Binding = serde_json::from_value(Data).unwrap();
            assert_ne!(Pinned.Trust(), Binding.Trust());
            let Allowed = Approved(&Pinned);
            assert_eq!(Allowed.Inputs.len(), 1);
            assert_eq!(Allowed.Inputs[0].Id(), Factory.Id());
            let Lease = crate::Screens::Ownership::Retain(&Permit, &Base).unwrap();
            let Choice = ArmillaryProtocol::ScreenComponent {
                Driver: Factory.Id().into(),
                Endpoint: Binding.Registration.clone(),
                Settings: Default::default(),
            };
            assert!(matches!(
                Factory.Open(&Pinned, &Choice, Lease).await,
                Err(Missing::Input)
            ));
            // An unconfigured or missing display never grants access to new hardware.
            assert!(Factory.Discover(&Pinned).await.is_empty());
        }
        for Source in Drivers.Sources {
            assert!(Source.Discover(&Binding).await.is_empty());
        }
        for Extra in Drivers.Extras {
            assert!(Extra.Discover(&Binding).await.is_empty());
        }
    }
}
