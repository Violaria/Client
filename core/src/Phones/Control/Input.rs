//! The node consumes the observation before handing an input to a driver.
//! Only the future returned by Prepare may issue input.
use super::*;
use crate::Screens::{
    Method,
    Motion::{Pixel, Region},
    MotionPolicy,
};
use futures_util::future::BoxFuture;

mod Accessory;
mod Android;
mod Calibration;
#[cfg(test)]
mod Conformance;
mod Cycle;
mod Launcher;
mod Paste;
mod Picture;
mod Registry;
mod Touch;
use ArmillaryProtocol::{ScreenAction, ScreenStep};
pub(in crate::Phones) use Registry::Runs;
pub(super) use Registry::{Connected, Inventory};

/// Old enrollments omit this field. An explicit pin is checked against the
/// production registry on every load and is part of the local trust digest.
#[derive(Clone, Default, Serialize)]
#[serde(transparent)]
pub(in crate::Phones) struct Selection(Option<String>);
impl<'de> Deserialize<'de> for Selection {
    fn deserialize<D: serde::Deserializer<'de>>(Data: D) -> std::result::Result<Self, D::Error> {
        let Name = String::deserialize(Data)?;
        if !Registry::Registered(&Name) {
            return Err(serde::de::Error::custom("Unregistered input driver"));
        }
        Ok(Self(Some(Name)))
    }
}
impl Selection {
    pub(in crate::Phones) fn Implicit(&self) -> bool {
        self.0.is_none()
    }
    fn Allows(&self, Id: &str) -> bool {
        self.0.as_ref().is_none_or(|Name| Name == Id)
    }
}

pub(super) fn Ordinary(Action: &PhoneAction) -> bool {
    matches!(
        Action,
        PhoneAction::Tap | PhoneAction::Swipe | PhoneAction::Input | PhoneAction::Key
    )
}

#[derive(Clone, Copy)]
pub(super) enum Write<'a> {
    Legacy(&'a PhoneOperation),
    Step(&'a str, &'a ScreenStep),
}

pub(super) struct Intent {
    Action: Option<ScreenAction>,
    Command: Value,
    Batch: Option<crate::Screens::Playback::Sequence>,
    Mapping: Option<Arc<Calibration::Cache>>,
}

#[derive(Clone, Copy)]
pub(super) struct Endpoint<'a> {
    pub Transport: &'a str,
    pub Component: &'a str,
    pub Guard: &'a Interrupt::Guard<'a>,
}

trait Driver: Sync + Send {
    fn Calibrate<'a>(&'a self, _Surface: Calibration::Surface<'a>) -> BoxFuture<'a, Outcome<()>> {
        Box::pin(async { Err(Deny()) })
    }
    fn Prepare<'a>(&'a self, Target: Endpoint<'a>, Input: Intent) -> Outcome<Issue<'a>>;
}

pub(super) type Issue<'a> = BoxFuture<'a, Delivery>;

// Transport acknowledgement alone is always Unconfirmed. There is no field
// for arbitrary diagnostics, input text, screen contents or backend errors.
#[derive(Debug)]
pub(super) enum Delivery {
    Verified,
    Refused(DeviceFault),
    Stale,
    Protected,
    Loading,
    Verification,
    Unconfirmed,
}

impl Delivery {
    pub(super) fn FromBridge(Result: Outcome<Value>) -> Self {
        match Result {
            Ok(Value::String(Text)) => match Text.as_str() {
                "Done" => Self::Verified,
                "Stale" => Self::Stale,
                "Protected" => Self::Protected,
                _ => Self::Unconfirmed,
            },
            Err(Error) if Error.Unknown != Some(true) => match Error.Code.as_str() {
                "Phone.Protected" => Self::Refused(Error),
                "Phone.Verification" => Self::Verification,
                "Phone.Loading" => Self::Loading,
                _ => Self::Unconfirmed,
            },
            _ => Self::Unconfirmed,
        }
    }
}

fn ControlCommand<'a>(
    Driver: &'a dyn Driver,
    Endpoint: Endpoint<'a>,
    Op: &PhoneOperation,
    Page: &Page,
) -> Outcome<Issue<'a>> {
    let Target = Pages::Target(Op, Page)?;
    let mut Command = Pages::ControlCommand(Op, &Page.View.Revision, Target);
    if let Some(Policy) = Endpoint.Guard.Policy {
        Policy
            .Prepare(&Op.Package, &mut Command)
            .map_err(|_| Deny())?;
    }
    Driver.Prepare(
        Endpoint,
        Intent {
            Action: None,
            Command,
            Batch: None,
            Mapping: None,
        },
    )
}

#[cfg(test)]
mod Tests;

#[cfg(all(test, unix))]
mod Lab;

impl Endpoint<'_> {
    async fn Invoke(&self, Command: &Value) -> Outcome<Value> {
        #[cfg(test)]
        if let Ok(Probe) = Conformance::Trace.try_with(Arc::clone) {
            return Probe.Invoke(Command).await;
        }
        self.Guard
            .Invoke(self.Transport, self.Component, Command)
            .await
    }
}
