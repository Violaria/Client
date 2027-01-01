//! Operator controls stay outside the session transcript and its tool grants.
use super::*;
use ArmillaryProtocol::{
    PhoneDirectory, PhoneHandoffRequest, PhoneHandoffView, PhoneState, PhoneView,
};
use uuid::Uuid;

struct Target {
    Label: String,
    Phone: PhoneView,
    Online: bool,
    Control: String,
    Outcome: String,
    Binding: String,
}
#[derive(Default)]
pub(crate) struct Panel {
    Targets: Vec<Target>,
    Enabled: bool,
    Index: usize,
    Pending: Option<Uuid>,
    Current: Option<PhoneHandoffView>,
    Expires: Option<Instant>,
    Lost: bool,
    Confirm: bool,
}

impl Panel {
    pub(super) fn Reply(&mut self, Id: Uuid, List: bool, Result: Result<Value>) -> Result<()> {
        if self.Pending != Some(Id) {
            return Ok(());
        }
        self.Pending = None;
        self.Lost = true;
        let Ok(Value) = Result else { return Ok(()) };
        if List {
            let Directory: PhoneDirectory = crate::Wire::Decode(&Value)?;
            self.Enabled = Directory.Enabled;
            for R in Directory.Items {
                self.Targets.push(Target {
                    Label: format!("{} · {} · v{}", R.NodeName, R.Phone.Name, R.BindingRevision),
                    Online: Directory.Control
                        && R.Binding == "Active"
                        && matches!(
                            R.Phone.State,
                            PhoneState::Connected | PhoneState::Human | PhoneState::Busy
                        ),
                    Control: R.Control,
                    Outcome: R.Outcome,
                    Binding: R.Binding,
                    Phone: R.Phone,
                });
            }
        } else {
            let View: PhoneHandoffView = crate::Wire::Decode(&Value)?;
            if !self
                .Targets
                .get(self.Index)
                .is_some_and(|T| T.Phone.PhoneId == View.PhoneId)
            {
                return Ok(());
            }
            self.Expires = View
                .Preview
                .as_ref()
                .map(|_| Instant::now() + Duration::from_secs(30));
            self.Current = Some(View);
        }
        self.Lost = false;
        Ok(())
    }

    pub(crate) fn Expire(&mut self) {
        if self
            .Expires
            .is_some_and(|Deadline| Instant::now() >= Deadline)
        {
            self.Current = None;
            self.Confirm = false;
            self.Expires = None;
            self.Lost = true;
        }
    }

    fn Actions(&self) -> Vec<(char, &'static str, M<'static>)> {
        let Pause = ('p', "Pause", M::HandoffPause);
        let Take = ('t', "Takeover", M::HandoffTake);
        let Return = ('r', "Return", M::HandoffReturn);
        match self.Current.as_ref().map(|View| View.State.as_str()) {
            Some("Busy")
                if self
                    .Current
                    .as_ref()
                    .is_some_and(|View| View.ActionVersion.is_some()) =>
            {
                vec![('s', "Stop", M::HandoffStopAction), Pause, Take]
            }
            Some("Ready" | "Busy") => vec![Pause, Take],
            Some("Paused") => vec![Take, ('r', "Return", M::HandoffResume)],
            Some("Human") => vec![Return],
            _ => vec![],
        }
    }

    pub(crate) fn Text(&self, Locale: &Locale) -> String {
        let Some(Target) = self.Targets.get(self.Index) else {
            return Locale.T(if self.Pending.is_some() {
                M::Loading
            } else if self.Lost {
                M::HandoffLost
            } else if !self.Enabled {
                M::PhoneDisabled
            } else {
                M::ListEmpty
            });
        };
        let StateLabel = if self.Pending.is_some() {
            M::Loading
        } else if self.Lost {
            M::HandoffLost
        } else if let Some(View) = &self.Current {
            crate::Views::HandoffState(&View.State)
        } else if !Target.Online {
            M::DeviceOffline
        } else {
            match Target.Phone.State {
                PhoneState::Connected => M::DeviceOnline,
                PhoneState::Busy => M::DevicePhoneBusy,
                PhoneState::Human => M::DevicePhoneHuman,
                PhoneState::Mismatch => M::DevicePhoneMismatch,
                PhoneState::Unauthorized => M::DevicePhoneUnauthorized,
                PhoneState::Offline => M::DeviceOffline,
            }
        };
        let mut Lines = vec![
            format!(
                "{}/{}  {}",
                self.Index + 1,
                self.Targets.len(),
                Target.Label
            ),
            Target.Phone.PhoneId.clone(),
            Locale.T(StateLabel),
        ];
        if self.Current.is_none() {
            if Target.Control != "Unknown" {
                Lines.push(Locale.T(crate::Views::HandoffState(&Target.Control)));
            }
            match Target.Binding.as_str() {
                "Frozen" => Lines.push(Locale.T(M::PhoneFrozen)),
                "Retired" => Lines.push(Locale.T(M::PhoneRetired)),
                _ => {}
            }
            match Target.Outcome.as_str() {
                "Unknown" | "Pending" => Lines.push(Locale.T(M::PhoneReview)),
                "Confirmed" => Lines.push(Locale.T(M::PhoneSuccess)),
                _ => {}
            }
            Lines.extend(
                Target
                    .Phone
                    .Applications
                    .iter()
                    .map(|App| crate::Views::PhoneApp(Locale, App)),
            );
        }
        if let Some(View) = self.Current.as_ref().and_then(|V| V.Preview.as_ref()) {
            Lines.extend(crate::Views::PhoneReview(Locale, View));
        }
        if self.Confirm {
            Lines.extend([Locale.T(M::HandoffConfirm), Locale.T(M::HandoffYes)]);
        } else if Target.Phone.RemoteHandoff != Some(true) {
            Lines.push(Locale.T(M::HandoffLocal));
        } else {
            Lines.push(
                self.Actions()
                    .into_iter()
                    .map(|(Key, _, Label)| format!("{Key} {}", Locale.T(Label)))
                    .collect::<Vec<_>>()
                    .join(" · "),
            );
        }
        Lines.join("\n")
    }
}

impl App {
    pub(super) fn OpenPhones(&mut self) {
        let Id = Uuid::new_v4();
        self.Dialog = Dialog::Phones(Box::new(Panel {
            Pending: Some(Id),
            ..Panel::default()
        }));
        self.DialogScroll = 0;
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            Reply {
                Request: Request::Phones(Id, true),
                Result: ArmillaryClientCore::Phones::PhoneList(&Client.0)
                    .await
                    .map(|List| json!(List)),
            }
        });
    }

    pub(super) fn PhoneKey(&mut self, Code: KeyCode) {
        let Dialog::Phones(Panel) = &mut self.Dialog else {
            return;
        };
        Panel.Expire();
        if Panel.Pending.is_some() {
            return;
        }
        let Operation = if Panel.Confirm {
            Panel.Confirm = false;
            if Code != KeyCode::Char('y') {
                return;
            }
            "Return"
        } else {
            match Code {
                KeyCode::Up | KeyCode::Down => {
                    Panel.Index = if Code == KeyCode::Up {
                        Panel.Index.saturating_sub(1)
                    } else {
                        (Panel.Index + 1).min(Panel.Targets.len().saturating_sub(1))
                    };
                    Panel.Expires = None;
                    Panel.Current = None;
                    Panel.Lost = false;
                    return;
                }
                KeyCode::Enter => "Inspect",
                KeyCode::Char(Key) => {
                    let Some((_, Operation, _)) =
                        Panel.Actions().into_iter().find(|(K, _, _)| *K == Key)
                    else {
                        return;
                    };
                    if Operation == "Return" {
                        Panel.Confirm = true;
                        return;
                    }
                    Operation
                }
                _ => return,
            }
        };
        let Some(Target) = Panel.Targets.get(Panel.Index) else {
            self.OpenPhones();
            return;
        };
        let ReceiptOnly =
            Operation == "Inspect" && matches!(Target.Outcome.as_str(), "Pending" | "Unknown");
        if !Target.Online || (Target.Phone.RemoteHandoff != Some(true) && !ReceiptOnly) {
            self.OpenPhones();
            return;
        }
        let Request = PhoneHandoffRequest {
            PhoneId: Target.Phone.PhoneId.clone(),
            Operation: Operation.into(),
            Version: Panel
                .Current
                .take()
                .filter(|_| Operation != "Inspect")
                .and_then(|View| {
                    if Operation == "Stop" {
                        View.ActionVersion
                    } else {
                        Some(View.Version)
                    }
                }),
        };
        let Id = Uuid::new_v4();
        Panel.Lost = false;
        Panel.Expires = None;
        Panel.Pending = Some(Id);
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            Reply {
                Request: Request::Phones(Id, false),
                Result: ArmillaryClientCore::Phones::PhoneControl(
                    &Client.0,
                    &Request.PhoneId,
                    &Request,
                )
                .await
                .map(|V| json!(V)),
            }
        });
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn StaleRepliesAndUnconfirmedHoldsCannotEnableReturn() {
        let Id = Uuid::new_v4();
        let mut Panel = Panel {
            Pending: Some(Id),
            ..Default::default()
        };
        Panel.Reply(Uuid::new_v4(), false, Ok(json!({}))).unwrap();
        assert_eq!(Panel.Pending, Some(Id));
        Panel
            .Reply(Id, false, Err(Failure::New("Phone.Offline", "Offline")))
            .unwrap();
        assert!(Panel.Lost && Panel.Actions().is_empty());
        for State in [
            "Ready", "Busy", "Paused", "Human", "Local", "Review", "Returned",
        ] {
            Panel.Current = Some(PhoneHandoffView {
                ActionVersion: (State == "Busy").then(|| "b".repeat(64)),
                ScreenUrl: None,
                Preview: None,
                PhoneId: "p".into(),
                State: State.into(),
                Version: "a".repeat(64),
            });
            assert_eq!(
                Panel
                    .Actions()
                    .iter()
                    .any(|(_, Operation, _)| *Operation == "Stop"),
                State == "Busy"
            );
            assert_eq!(
                Panel.Actions().iter().any(|(_, Op, _)| *Op == "Return"),
                matches!(State, "Paused" | "Human")
            );
        }
    }
}
