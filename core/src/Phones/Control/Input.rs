//! The node consumes the observation before handing an input to a driver.
//! Only the future returned by Prepare may issue input.
use super::*;
use futures_util::future::BoxFuture;

mod Android;

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub(in crate::Phones) enum Selection {
    #[default]
    #[serde(skip)]
    Legacy,
    Android,
}

impl Selection {
    pub(in crate::Phones) fn Implicit(&self) -> bool {
        matches!(self, Self::Legacy)
    }

    pub(super) fn Driver(self) -> &'static dyn Driver {
        match self {
            Self::Legacy | Self::Android => &Android::Bridge,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Activate,
    Scroll,
    PresetText,
    PageBack,
    Touch,
    Drag,
    EditText,
    SystemBack,
}

impl Kind {
    pub(super) fn For(Op: &PhoneOperation, Page: Option<&Page>) -> Option<Self> {
        let Visual = Op.Gesture.is_some() || Page.is_some_and(|P| P.Visual.is_some());
        Some(match (&Op.Action, Visual) {
            (PhoneAction::Tap, false) => Self::Activate,
            (PhoneAction::Swipe, false) => Self::Scroll,
            (PhoneAction::Input, false) => Self::PresetText,
            (PhoneAction::Key, false) => Self::PageBack,
            (PhoneAction::Tap, true) => Self::Touch,
            (PhoneAction::Swipe, true) => Self::Drag,
            (PhoneAction::Input, true) => Self::EditText,
            (PhoneAction::Key, true) => Self::SystemBack,
            _ => return None,
        })
    }
}

pub(super) struct Intent<'a> {
    Kind: Kind,
    Operation: &'a PhoneOperation,
    Revision: &'a str,
    Target: Target<'a>,
}

enum Target<'a> {
    Control(Option<u64>),
    Viewport(&'a Value, &'a Controls::Display),
}

pub(super) struct Endpoint<'a> {
    pub Transport: &'a str,
    pub Component: &'a str,
    pub Guard: &'a Interrupt::Guard<'a>,
}

pub(super) trait Driver: Sync {
    fn Supports(&self, Kind: Kind) -> bool;
    fn Prepare<'a>(&'a self, Target: Endpoint<'a>, Input: Intent<'a>) -> Outcome<Issue<'a>>;
}

pub(super) type Issue<'a> = BoxFuture<'a, Delivery>;

// Transport acknowledgement alone is always Unconfirmed. There is no field
// for arbitrary diagnostics, input text, screen contents or backend errors.
pub(super) enum Delivery {
    Verified,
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
                "Phone.Verification" => Self::Verification,
                "Phone.Loading" => Self::Loading,
                _ => Self::Unconfirmed,
            },
            _ => Self::Unconfirmed,
        }
    }
}

pub(super) fn Prepare<'a>(
    Driver: &'a dyn Driver,
    Endpoint: Endpoint<'a>,
    Kind: Kind,
    Op: &'a PhoneOperation,
    Page: Option<&'a Page>,
) -> Outcome<Issue<'a>> {
    let Page = Page.ok_or_else(Stale)?;
    if !Driver.Supports(Kind) {
        return Err(Deny());
    }
    let Target = match Kind {
        Kind::Activate | Kind::Scroll | Kind::PresetText | Kind::PageBack => {
            Target::Control(Pages::Target(Op, Page)?)
        }
        Kind::Touch | Kind::Drag | Kind::EditText | Kind::SystemBack => {
            let (Check, Display) = Visual::Target(Op, Page, Endpoint.Guard.Policy)?;
            Target::Viewport(Check, Display)
        }
    };
    Driver.Prepare(
        Endpoint,
        Intent {
            Kind,
            Operation: Op,
            Target,
            Revision: &Page.View.Revision,
        },
    )
}

#[cfg(test)]
mod Tests;
