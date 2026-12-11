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
/// The value `text` states for `control`, one list item per line.
fn ParseValue(Control: &ModelControlContract, Text: &str) -> Option<Value> {
    let Text = Text.trim();
    match Control.Kind.as_str() {
        "Enum" => Control
            .Values
            .iter()
            .flatten()
            .any(|Value| Value == Text)
            .then(|| json!(Text)),
        "Boolean" => match Text.to_ascii_lowercase().as_str() {
            "true" | "on" => Some(json!(true)),
            "false" | "off" => Some(json!(false)),
            _ => None,
        },
        "Integer" => Text.parse::<i64>().ok().map(|Number| json!(Number)),
        "Number" => Text
            .parse::<f64>()
            .ok()
            .filter(|Number| Number.is_finite())
            .map(|Number| json!(Number)),
        "List" => Some(json!(
            Text.lines()
                .filter(|Line| !Line.is_empty())
                .collect::<Vec<_>>()
        )),
        _ => None,
    }
}

impl App {
    /// The Session's settings: the snapshot's, which follow every change, or
    /// those the dialog read.
    pub(crate) fn SessionSettings(&self) -> Option<SessionSettings> {
        self.Snapshot()
            .and_then(|Snapshot| Snapshot.get("Settings"))
            .or_else(|| self.SettingsView.as_ref().map(|View| &View["Settings"]))
            .and_then(|Value| serde_json::from_value(Value.clone()).ok())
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
    pub(super) fn SetCommand(&mut self, Text: &str) -> Result<Handled> {
        let Rest = Remainder(Text, &["/set"]);
        let (Name, Value) = Rest
            .split_once(|Character: char| Character.is_whitespace())
            .map_or((Rest, ""), |(Name, Value)| (Name, Value));
        if Name.is_empty() {
            self.OpenSettings()?;
            return Ok(Handled::Clear);
        }
        let Name = Name.to_owned();
        if Value.trim().eq_ignore_ascii_case("Default") {
            self.PublishSettings(move |Update| {
                Update.Controls.remove(&Name);
            })?;
            return Ok(Handled::Clear);
        }
        let Value = Value.to_owned();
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
            let Result = async {
                let View: ArmillaryProtocol::SessionSettingsView = crate::Wire::Decode(
                    &Client
                        .Request(Command::Session(SessionCommand::Settings(Session.clone())))
                        .await?,
                )?;
                let Control = View
                    .Controls
                    .get(&Name)
                    .ok_or_else(|| Failure::New("Controls.Unknown", Unknown))?;
                let Parsed = ParseValue(Control, &Value)
                    .ok_or_else(|| Failure::New("Controls.Invalid", Invalid))?;
                let mut Update = UpdateOf(&View.Settings);
                Update.Controls.insert(Name, Parsed);
                Client
                    .Request(Command::Session(SessionCommand::PublishSettings {
                        Session: Session.clone(),
                        Update,
                    }))
                    .await
            }
            .await;
            Reply {
                Result,
                Request: Request::SettingsSaved(Session),
            }
        });
        Ok(Handled::Clear)
    }
    /// `/instructions text`, `/instructions append|replace [text]`, `/instructions clear`.
    pub(super) fn InstructionsCommand(&mut self, Text: &str) -> Result<Handled> {
        let Rest = Remainder(Text, &["/instructions"]);
        let (First, After) = Rest
            .split_once(|Character: char| Character.is_whitespace())
            .map_or((Rest, ""), |(First, After)| (First, After.trim()));
        match First {
            "Clear" if After.is_empty() => {
                self.PublishSettings(|Update| Update.Instructions = None)?
            }
            "Append" | "Replace" => {
                let Mode = First.to_owned();
                let Text = (!After.is_empty()).then(|| After.to_owned());
                self.PublishSettings(move |Update| {
                    Update.InstructionsMode = Mode;
                    if Text.is_some() {
                        Update.Instructions = Text;
                    }
                })?
            }
            // The input becomes the multi-line editor of the current instructions.
            "" => {
                let Text = self
                    .SessionSettings()
                    .and_then(|Settings| Settings.Instructions)
                    .unwrap_or_default();
                self.Editor.Replace(format!("/instructions {Text}"));
                return Ok(Handled::Keep);
            }
            _ => {
                let Text = Rest.trim().to_owned();
                self.PublishSettings(move |Update| Update.Instructions = Some(Text))?
            }
        }
        Ok(Handled::Clear)
    }
    /// Publishes the Session's current settings with `change` applied.
    fn PublishSettings(
        &mut self,
        Change: impl FnOnce(&mut SessionSettingsUpdate) + Send + 'static,
    ) -> Result<()> {
        let Session = self.SelectedSession()?;
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            let Result = async {
                let View: ArmillaryProtocol::SessionSettingsView = crate::Wire::Decode(
                    &Client
                        .Request(Command::Session(SessionCommand::Settings(Session.clone())))
                        .await?,
                )?;
                let mut Update = UpdateOf(&View.Settings);
                Change(&mut Update);
                Client
                    .Request(Command::Session(SessionCommand::PublishSettings {
                        Session: Session.clone(),
                        Update,
                    }))
                    .await
            }
            .await;
            Reply {
                Result,
                Request: Request::SettingsSaved(Session),
            }
        });
        Ok(())
    }
}

/// The update that keeps `settings` as they are.
fn UpdateOf(Settings: &SessionSettings) -> SessionSettingsUpdate {
    SessionSettingsUpdate {
        ExpectedRevision: Settings.Revision,
        Controls: Settings.Controls.clone(),
        Instructions: Settings.Instructions.clone(),
        InstructionsMode: Settings.InstructionsMode.clone(),
        IdleCompaction: Settings.IdleCompaction,
    }
}

#[cfg(test)]
mod Tests {
    use super::*;

    fn Control(Value: Value) -> ModelControlContract {
        serde_json::from_value(Value).unwrap()
    }

    #[test]
    fn ValuesAreReadByTheirControlKind() {
        let Effort = Control(json!({"Kind":"Enum","Values":["low","high"],"Default":null}));
        assert_eq!(ParseValue(&Effort, " high "), Some(json!("high")));
        assert_eq!(ParseValue(&Effort, "Max"), None);
        let Seed = Control(json!({"Kind":"integer","Minimum":0.0,"Maximum":10.0,"Default":null}));
        assert_eq!(ParseValue(&Seed, "7"), Some(json!(7)));
        assert_eq!(ParseValue(&Seed, "7.5"), None);
        let Temperature = Control(json!({"Kind":"number","Default":null}));
        assert_eq!(ParseValue(&Temperature, "0.3"), Some(json!(0.3)));
        let Stop = Control(json!({"Kind":"List","MaxItems":4,"Default":null}));
        assert_eq!(
            ParseValue(&Stop, "END\n\nSTOP"),
            Some(json!(["END", "STOP"]))
        );
        assert_eq!(ValueText(&json!(["END", "a b"])), "\"END\" \"a b\"");
    }
}
