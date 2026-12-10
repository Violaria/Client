//! The Session settings dialog and the `/set` and `/instructions` commands.
//! Every change publishes the whole settings against the revision last seen;
//! the Host announces it, so every open client shows the new settings.
use super::actions::Handled;
use super::*;
use armillaryProtocol::{ModelControlContract, SessionSettings, SessionSettingsUpdate};
use std::collections::BTreeMap;

/// The standard controls in display order.
pub(crate) const STANDARD: &[&str] = &[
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
fn standardMessage(name: &str) -> Option<M<'static>> {
    Some(match name {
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
pub(crate) fn controlName(locale: &Locale, name: &str) -> String {
    standardMessage(name).map_or_else(|| name.to_owned(), |message| locale.t(message))
}
/// A control value as one line of text.
pub(crate) fn valueText(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .map(|item| format!("{:?}", item.as_str().unwrap_or_default()))
            .collect::<Vec<_>>()
            .join(" "),
        other => other.to_string(),
    }
}
/// The value `text` states for `control`, one list item per line.
fn parseValue(control: &ModelControlContract, text: &str) -> Option<Value> {
    let text = text.trim();
    match control.kind.as_str() {
        "enum" => control
            .values
            .iter()
            .flatten()
            .any(|value| value == text)
            .then(|| json!(text)),
        "boolean" => match text {
            "true" | "on" => Some(json!(true)),
            "false" | "off" => Some(json!(false)),
            _ => None,
        },
        "integer" => text.parse::<i64>().ok().map(|number| json!(number)),
        "number" => text
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
            .map(|number| json!(number)),
        "list" => Some(json!(
            text.lines()
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
        )),
        _ => None,
    }
}

impl App {
    /// The Session's settings: the snapshot's, which follow every change, or
    /// those the dialog read.
    pub(crate) fn sessionSettings(&self) -> Option<SessionSettings> {
        self.snapshot()
            .and_then(|snapshot| snapshot.get("settings"))
            .or_else(|| self.settingsView.as_ref().map(|view| &view["settings"]))
            .and_then(|value| serde_json::from_value(value.clone()).ok())
    }
    /// The controls the Session's model offers, as the dialog read them.
    pub(crate) fn offeredControls(&self) -> BTreeMap<String, ModelControlContract> {
        self.settingsView
            .as_ref()
            .and_then(|view| serde_json::from_value(view["controls"].clone()).ok())
            .unwrap_or_default()
    }
    pub(crate) fn settingsRows(&self) -> Vec<SettingsRow> {
        let controls = self.offeredControls();
        let mut names: Vec<_> = STANDARD
            .iter()
            .filter(|name| controls.contains_key(**name))
            .copied()
            .map(str::to_owned)
            .collect();
        names.extend(
            controls
                .keys()
                .filter(|name| !STANDARD.contains(&name.as_str()))
                .cloned(),
        );
        [SettingsRow::Instructions, SettingsRow::IdleCompaction]
            .into_iter()
            .chain(names.into_iter().map(SettingsRow::Control))
            .collect()
    }
    pub(super) fn openSettings(&mut self) -> Result<()> {
        let session = self.selectedSession()?;
        self.dialog = Dialog::Settings;
        self.selected = 0;
        self.settingsView = None;
        self.spawn(
            Request::Settings(session.clone()),
            Command::Session(SessionCommand::Settings(session)),
        );
        Ok(())
    }
    pub(super) fn settingsKey(&mut self, code: KeyCode) -> Result<()> {
        let rows = self.settingsRows();
        match code {
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected = (self.selected + 1).min(rows.len().saturating_sub(1)),
            KeyCode::Delete | KeyCode::Backspace => match rows.get(self.selected) {
                Some(SettingsRow::Instructions) => {
                    self.publishSettings(|update| update.instructions = None)?
                }
                Some(SettingsRow::IdleCompaction) => {
                    self.publishSettings(|update| update.idleCompaction = None)?
                }
                Some(SettingsRow::Control(name)) => {
                    let name = name.clone();
                    self.publishSettings(move |update| {
                        update.controls.remove(&name);
                    })?
                }
                None => {}
            },
            KeyCode::Enter => match rows.get(self.selected) {
                Some(SettingsRow::Instructions) => {
                    let text = self
                        .sessionSettings()
                        .and_then(|settings| settings.instructions)
                        .unwrap_or_default();
                    self.dialog = Dialog::None;
                    self.editor.replace(format!("/instructions {text}"));
                }
                Some(SettingsRow::IdleCompaction) => {
                    let next = match self.sessionSettings().and_then(|s| s.idleCompaction) {
                        None => Some(true),
                        Some(true) => Some(false),
                        Some(false) => None,
                    };
                    self.publishSettings(move |update| update.idleCompaction = next)?;
                }
                Some(SettingsRow::Control(name)) => {
                    let control = self.offeredControls().remove(name);
                    let current = self
                        .sessionSettings()
                        .and_then(|settings| settings.controls.get(name).cloned());
                    let value = match (&current, control.as_ref().map(|c| c.kind.as_str())) {
                        (Some(Value::Array(items)), _) => items
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("\n"),
                        (Some(value), _) => valueText(value),
                        (None, _) => String::new(),
                    };
                    let separator = if control.as_ref().is_some_and(|c| c.kind == "list") {
                        "\n"
                    } else {
                        " "
                    };
                    self.notice = control
                        .as_ref()
                        .map(|control| self.controlHint(control))
                        .unwrap_or_default();
                    self.dialog = Dialog::None;
                    self.editor
                        .replace(format!("/set {name}{separator}{value}"));
                }
                None => {}
            },
            _ => {}
        }
        Ok(())
    }
    /// What a control accepts: its choices or its range.
    fn controlHint(&self, control: &ModelControlContract) -> String {
        match (&control.values, control.minimum, control.maximum) {
            (Some(values), _, _) => self.locale.t(M::SettingsControlChoices {
                values: &values.join(", "),
            }),
            (_, Some(minimum), Some(maximum)) => self.locale.t(M::SettingsControlRange {
                minimum: &minimum.to_string(),
                maximum: &maximum.to_string(),
            }),
            _ => String::new(),
        }
    }
    /// `/set name value`, `/set name default`; a list takes one item per line.
    pub(super) fn setCommand(&mut self, text: &str) -> Result<Handled> {
        let rest = remainder(text, &["/set"]);
        let (name, value) = rest
            .split_once(|character: char| character.is_whitespace())
            .map_or((rest, ""), |(name, value)| (name, value));
        if name.is_empty() {
            self.openSettings()?;
            return Ok(Handled::Clear);
        }
        let name = name.to_owned();
        if value.trim() == "default" {
            self.publishSettings(move |update| {
                update.controls.remove(&name);
            })?;
            return Ok(Handled::Clear);
        }
        let value = value.to_owned();
        let session = self.selectedSession()?;
        let client = self.client.clone();
        // The texts are made here: the locale stays on this thread.
        let unknown = self.locale.t(M::SettingsControlInvalid {
            name: &name,
            value: value.trim(),
        });
        let invalid = self.locale.t(M::SettingsControlInvalid {
            name: &controlName(&self.locale, &name),
            value: value.trim(),
        });
        self.jobs.spawn(async move {
            let result = async {
                let view: armillaryProtocol::SessionSettingsView = crate::wire::decode(
                    &client
                        .request(Command::Session(SessionCommand::Settings(session.clone())))
                        .await?,
                )?;
                let control = view
                    .controls
                    .get(&name)
                    .ok_or_else(|| Failure::new("controls.unknown", unknown))?;
                let parsed = parseValue(control, &value)
                    .ok_or_else(|| Failure::new("controls.invalid", invalid))?;
                let mut update = updateOf(&view.settings);
                update.controls.insert(name, parsed);
                client
                    .request(Command::Session(SessionCommand::PublishSettings {
                        session: session.clone(),
                        update,
                    }))
                    .await
            }
            .await;
            Reply {
                result,
                request: Request::SettingsSaved(session),
            }
        });
        Ok(Handled::Clear)
    }
    /// `/instructions text`, `/instructions append|replace [text]`, `/instructions clear`.
    pub(super) fn instructionsCommand(&mut self, text: &str) -> Result<Handled> {
        let rest = remainder(text, &["/instructions"]);
        let (first, after) = rest
            .split_once(|character: char| character.is_whitespace())
            .map_or((rest, ""), |(first, after)| (first, after.trim()));
        match first {
            "clear" if after.is_empty() => {
                self.publishSettings(|update| update.instructions = None)?
            }
            "append" | "replace" => {
                let mode = first.to_owned();
                let text = (!after.is_empty()).then(|| after.to_owned());
                self.publishSettings(move |update| {
                    update.instructionsMode = mode;
                    if text.is_some() {
                        update.instructions = text;
                    }
                })?
            }
            // The input becomes the multi-line editor of the current instructions.
            "" => {
                let text = self
                    .sessionSettings()
                    .and_then(|settings| settings.instructions)
                    .unwrap_or_default();
                self.editor.replace(format!("/instructions {text}"));
                return Ok(Handled::Keep);
            }
            _ => {
                let text = rest.trim().to_owned();
                self.publishSettings(move |update| update.instructions = Some(text))?
            }
        }
        Ok(Handled::Clear)
    }
    /// Publishes the Session's current settings with `change` applied.
    fn publishSettings(
        &mut self,
        change: impl FnOnce(&mut SessionSettingsUpdate) + Send + 'static,
    ) -> Result<()> {
        let session = self.selectedSession()?;
        let client = self.client.clone();
        self.jobs.spawn(async move {
            let result = async {
                let view: armillaryProtocol::SessionSettingsView = crate::wire::decode(
                    &client
                        .request(Command::Session(SessionCommand::Settings(session.clone())))
                        .await?,
                )?;
                let mut update = updateOf(&view.settings);
                change(&mut update);
                client
                    .request(Command::Session(SessionCommand::PublishSettings {
                        session: session.clone(),
                        update,
                    }))
                    .await
            }
            .await;
            Reply {
                result,
                request: Request::SettingsSaved(session),
            }
        });
        Ok(())
    }
}

/// The update that keeps `settings` as they are.
fn updateOf(settings: &SessionSettings) -> SessionSettingsUpdate {
    SessionSettingsUpdate {
        expectedRevision: settings.revision,
        controls: settings.controls.clone(),
        instructions: settings.instructions.clone(),
        instructionsMode: settings.instructionsMode.clone(),
        idleCompaction: settings.idleCompaction,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn control(value: Value) -> ModelControlContract {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn valuesAreReadByTheirControlKind() {
        let effort = control(json!({"kind":"enum","values":["low","high"],"default":null}));
        assert_eq!(parseValue(&effort, " high "), Some(json!("high")));
        assert_eq!(parseValue(&effort, "max"), None);
        let seed = control(json!({"kind":"integer","minimum":0.0,"maximum":10.0,"default":null}));
        assert_eq!(parseValue(&seed, "7"), Some(json!(7)));
        assert_eq!(parseValue(&seed, "7.5"), None);
        let temperature = control(json!({"kind":"number","default":null}));
        assert_eq!(parseValue(&temperature, "0.3"), Some(json!(0.3)));
        let stop = control(json!({"kind":"list","maxItems":4,"default":null}));
        assert_eq!(
            parseValue(&stop, "END\n\nSTOP"),
            Some(json!(["END", "STOP"]))
        );
        assert_eq!(valueText(&json!(["END", "a b"])), "\"END\" \"a b\"");
    }
}
