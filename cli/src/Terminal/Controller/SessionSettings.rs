//! The Session settings dialog and the `/set` and `/instructions` commands.
//! Every change publishes the whole settings against the revision last seen;
//! the Host announces it, so every open client shows the new settings.
use super::Actions::Handled;
use super::*;
use ArmillaryProtocol::{ModelControlContract, SessionSettings, SessionSettingsUpdate};
use std::collections::BTreeMap;

/// The standard controls in display order.
pub(crate) const Standard: &[&str] = &[
    "temperature",
    "topP",
    "topK",
    "minP",
    "maxOutputTokens",
    "reasoningEffort",
    "seed",
    "stop",
    "presencePenalty",
    "frequencyPenalty",
    "repetitionPenalty",
];
fn StandardMessage(Name: &str) -> Option<M<'static>> {
    Some(match Name {
        "temperature" => M::ControlTemperature,
        "topP" => M::ControlTopP,
        "topK" => M::ControlTopK,
        "minP" => M::ControlMinP,
        "maxOutputTokens" => M::ControlMaxOutputTokens,
        "reasoningEffort" => M::ControlReasoningEffort,
        "seed" => M::ControlSeed,
        "stop" => M::ControlStop,
        "presencePenalty" => M::ControlPresencePenalty,
        "frequencyPenalty" => M::ControlFrequencyPenalty,
        "repetitionPenalty" => M::ControlRepetitionPenalty,
        _ => return None,
    })
}

/// One row of the settings dialog.
pub(crate) enum SettingsRow {
    Instructions,
    IdleCompaction,
    Control(String),
}

/// A control's display name.
pub(crate) fn ControlName(Locale: &Locale, Name: &str) -> String {
    StandardMessage(Name).map_or_else(|| Name.to_owned(), |Phrase| Locale.T(Phrase))
}
/// A control value as one line of text.
pub(crate) fn ValueText(Value: &Value) -> String {
    match Value {
        Value::String(Text) => Text.clone(),
        Value::Array(Items) => Items
            .iter()
            .map(|Item| format!("{:?}", Item.as_str().unwrap_or_default()))
            .collect::<Vec<_>>()
            .join(" "),
        Other => Other.to_string(),
    }
}
use ArmillaryClientOrchestration::Settings as Shared;
impl App {
    /// The Session's settings: the snapshot's, which follow every change, or
    /// those the dialog read.
    pub(crate) fn SessionSettings(&self) -> Option<SessionSettings> {
        self.Conversation()
            .ok()
            .and_then(|State| State.Model().Settings.clone())
            .or_else(|| {
                self.SettingsView
                    .as_ref()
                    .and_then(|View| crate::Wire::Decode(&View["Settings"]).ok())
            })
    }
    /// The controls the Session's model offers, as the dialog read them.
    pub(crate) fn OfferedControls(&self) -> BTreeMap<String, ModelControlContract> {
        self.SettingsView
            .as_ref()
            .and_then(|View| serde_json::from_value(View["Controls"].clone()).ok())
            .unwrap_or_default()
    }
    pub(crate) fn SettingsRows(&self) -> Vec<SettingsRow> {
        let Controls = self.OfferedControls();
        let mut Names: Vec<_> = Standard
            .iter()
            .filter(|Name| Controls.contains_key(**Name))
            .copied()
            .map(str::to_owned)
            .collect();
        Names.extend(
            Controls
                .keys()
                .filter(|Name| !Standard.contains(&Name.as_str()))
                .cloned(),
        );
        [SettingsRow::Instructions, SettingsRow::IdleCompaction]
            .into_iter()
            .chain(Names.into_iter().map(SettingsRow::Control))
            .collect()
    }
    pub(super) fn OpenSettings(&mut self) -> Result<()> {
        let Session = self.SelectedSession()?;
        self.Dialog = Dialog::Settings;
        self.Selected = 0;
        self.SettingsView = None;
        self.Spawn(
            Request::Settings(Session.clone()),
            Command::Session(SessionCommand::Settings(Session)),
        );
        Ok(())
    }
    pub(super) fn SettingsKey(&mut self, Code: KeyCode) -> Result<()> {
        let Rows = self.SettingsRows();
        match Code {
            KeyCode::Up => self.Selected = self.Selected.saturating_sub(1),
            KeyCode::Down => self.Selected = (self.Selected + 1).min(Rows.len().saturating_sub(1)),
            KeyCode::Delete | KeyCode::Backspace => match Rows.get(self.Selected) {
                Some(SettingsRow::Instructions) => {
                    self.PublishSettings(|Update| Update.Instructions = None)?
                }
                Some(SettingsRow::IdleCompaction) => {
                    self.PublishSettings(|Update| Update.IdleCompaction = None)?
                }
                Some(SettingsRow::Control(Name)) => {
                    let Name = Name.clone();
                    self.PublishSettings(move |Update| {
                        Update.Controls.remove(&Name);
                    })?
                }
                None => {}
            },
            KeyCode::Enter => match Rows.get(self.Selected) {
                Some(SettingsRow::Instructions) => {
                    let Text = self
                        .SessionSettings()
                        .and_then(|Settings| Settings.Instructions)
                        .unwrap_or_default();
                    self.Dialog = Dialog::None;
                    self.Editor.Replace(format!("/instructions {Text}"));
                }
                Some(SettingsRow::IdleCompaction) => {
                    let Next = match self.SessionSettings().and_then(|S| S.IdleCompaction) {
                        None => Some(true),
                        Some(true) => Some(false),
                        Some(false) => None,
                    };
                    self.PublishSettings(move |Update| Update.IdleCompaction = Next)?;
                }
                Some(SettingsRow::Control(Name)) => {
                    let Control = self.OfferedControls().remove(Name);
                    let Current = self
                        .SessionSettings()
                        .and_then(|Settings| Settings.Controls.get(Name).cloned());
                    let Value = match (&Current, Control.as_ref().map(|C| C.Kind.as_str())) {
                        (Some(Value::Array(Items)), _) => Items
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("\n"),
                        (Some(Value), _) => ValueText(Value),
                        (None, _) => String::new(),
                    };
                    let Separator = if Control.as_ref().is_some_and(|C| C.Kind == "List") {
                        "\n"
                    } else {
                        " "
                    };
                    self.Notice = Control
                        .as_ref()
                        .map(|Control| self.ControlHint(Control))
                        .unwrap_or_default();
                    self.Dialog = Dialog::None;
                    self.Editor
                        .Replace(format!("/set {Name}{Separator}{Value}"));
                }
                None => {}
            },
            _ => {}
        }
        Ok(())
    }
    /// What a control accepts: its choices or its range.
    fn ControlHint(&self, Control: &ModelControlContract) -> String {
        match (&Control.Values, Control.Minimum, Control.Maximum) {
            (Some(Values), _, _) => self.Locale.T(M::SettingsControlChoices {
                Values: &Values.join(", "),
            }),
            (_, Some(Minimum), Some(Maximum)) => self.Locale.T(M::SettingsControlRange {
                Minimum: &Minimum.to_string(),
                Maximum: &Maximum.to_string(),
            }),
            _ => String::new(),
        }
    }
    /// `/set name value`, `/set name default`; a list takes one item per line.
    pub(super) fn SetCommand(&mut self, Name: String, Value: String) -> Result<Handled> {
        let Session = self.SelectedSession()?;
        let Client = self.Client.clone();
        // The texts are made here: the locale stays on this thread.
        let Unknown = self.Locale.T(M::SettingsControlInvalid {
            Name: &Name,
            Value: Value.trim(),
        });
        let Invalid = self.Locale.T(M::SettingsControlInvalid {
            Name: &ControlName(&self.Locale, &Name),
            Value: Value.trim(),
        });
        self.Jobs.spawn(async move {
            let Result = Shared::SetControl(&Client, &Session, Name, Value)
                .await
                .map_err(|Error| match Error.Code.as_str() {
                    "Controls.Unknown" => Failure::New("Controls.Unknown", Unknown),
                    "Controls.Invalid" => Failure::New("Controls.Invalid", Invalid),
                    _ => Error,
                });
            Reply {
                Result,
                Request: Request::SettingsSaved(Session),
            }
        });
        Ok(Handled::Clear)
    }
    /// `/instructions text`, `/instructions append|replace [text]`, `/instructions clear`.
    pub(super) fn InstructionsCommand(
        &mut self,
        Change: Option<Shared::Instructions>,
    ) -> Result<Handled> {
        if let Some(Change) = Change {
            self.PublishSettings(move |Update| Change.Apply(Update))?;
            return Ok(Handled::Clear);
        }
        let Text = self
            .SessionSettings()
            .and_then(|Settings| Settings.Instructions)
            .unwrap_or_default();
        self.Editor.Replace(format!("/instructions {Text}"));
        Ok(Handled::Keep)
    }
    /// Publishes the Session's current settings with `change` applied.
    fn PublishSettings(
        &mut self,
        Change: impl FnOnce(&mut SessionSettingsUpdate) + Send + 'static,
    ) -> Result<()> {
        let Session = self.SelectedSession()?;
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            let Result = Shared::Publish(&Client, &Session, |_, Update| {
                Change(Update);
                Ok(())
            })
            .await;
            Reply {
                Result,
                Request: Request::SettingsSaved(Session),
            }
        });
        Ok(())
    }
}

#[test]
fn SettingsListsDisplayQuotedItems() {
    assert_eq!(ValueText(&json!(["END", "a b"])), "\"END\" \"a b\"");
}
