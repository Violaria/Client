use crate::{
    Locale,
    Messages::Message as M,
    Transport::{Failure, Result},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::{collections::BTreeMap, path::Path};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Send,
    Newline,
    Menu,
    Inputs,
    Quit,
    Clear,
    Cancel,
    Previous,
    Next,
    Undo,
    Redo,
    Retry,
    Follow,
    Reasoning,
    Workbench,
}
impl Action {
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "send" => Self::Send,
            "newline" => Self::Newline,
            "menu" => Self::Menu,
            "inputs" => Self::Inputs,
            "quit" => Self::Quit,
            "clear" => Self::Clear,
            "cancel" => Self::Cancel,
            "previous" => Self::Previous,
            "next" => Self::Next,
            "undo" => Self::Undo,
            "redo" => Self::Redo,
            "retry" => Self::Retry,
            "follow" => Self::Follow,
            "reasoning" => Self::Reasoning,
            "workbench" => Self::Workbench,
            _ => return None,
        })
    }
    fn label(self) -> M<'static> {
        match self {
            Self::Send => M::TuiSend,
            Self::Newline => M::TuiNewline,
            Self::Menu => M::Commands,
            Self::Inputs => M::Inputs,
            Self::Quit => M::TuiQuit,
            Self::Clear => M::TuiClear,
            Self::Cancel => M::Cancel,
            Self::Previous => M::TuiHistoryPrev,
            Self::Next => M::TuiHistoryNext,
            Self::Undo => M::TuiUndo,
            Self::Redo => M::TuiRedo,
            Self::Retry => M::RetrySubmission,
            Self::Follow => M::TuiFollow,
            Self::Reasoning => M::TuiReasoning,
            Self::Workbench => M::WorkbenchPrefixKey,
        }
    }
}
pub struct Keys {
    entries: Vec<(KeyCode, KeyModifiers, String, Action)>,
}
fn invalid() -> Failure {
    Failure::new("terminal.keys", "Invalid or conflicting key map")
}
fn parse(key: &str) -> Result<(KeyCode, KeyModifiers)> {
    let lowered = key.to_ascii_lowercase();
    let mut parts = lowered.split('+');
    let first = parts.next().ok_or_else(invalid)?;
    let (mods, last) = if let Some(last) = parts.next() {
        if parts.next().is_some() {
            return Err(invalid());
        }
        (
            match first {
                "ctrl" => KeyModifiers::CONTROL,
                "alt" => KeyModifiers::ALT,
                "shift" if last == "enter" => KeyModifiers::SHIFT,
                _ => return Err(invalid()),
            },
            last,
        )
    } else {
        (KeyModifiers::NONE, first)
    };
    let code = if last == "enter" {
        KeyCode::Enter
    } else if let Some(digits) = last.strip_prefix('f').filter(|digits| !digits.is_empty()) {
        let number = digits.parse::<u8>().map_err(|_| invalid())?;
        if !(1..=12).contains(&number) {
            return Err(invalid());
        }
        KeyCode::F(number)
    } else {
        let mut chars = last.chars();
        let character = chars.next().ok_or_else(invalid)?;
        if chars.next().is_some() || !character.is_ascii_lowercase() || mods.is_empty() {
            return Err(invalid());
        }
        KeyCode::Char(character)
    };
    if matches!(code, KeyCode::F(1 | 2 | 6 | 7))
        || matches!(
            (code, mods),
            (KeyCode::Char('i' | 'j' | 'm' | 'h'), KeyModifiers::CONTROL)
        )
    {
        return Err(invalid());
    }
    Ok((code, mods))
}
/// The key map before any change.
pub(super) const DEFAULTS: &str = include_str!("../../../examples/terminal-keys.json");
impl Keys {
    pub fn load(path: Option<&Path>) -> Result<Self> {
        let mut defaults: BTreeMap<String, Vec<String>> =
            serde_json::from_str(DEFAULTS).expect("Default bindings");
        if let Some(path) = path {
            let overrides: BTreeMap<String, Vec<String>> =
                serde_json::from_slice(&std::fs::read(path).map_err(|_| invalid())?)
                    .map_err(|_| invalid())?;
            // Earlier key files could assign these newly introduced shortcuts to other actions.
            // An explicit assignment takes precedence over a newly introduced default.
            for action in ["newline", "menu", "inputs", "clear", "follow"] {
                if !overrides.contains_key(action) {
                    let assigned = overrides.values().flatten();
                    defaults
                        .get_mut(action)
                        .expect("Default action")
                        .retain(|key| {
                            !assigned
                                .clone()
                                .any(|other| other.eq_ignore_ascii_case(key))
                        });
                }
            }
            for (name, bindings) in overrides {
                if Action::named(&name).is_none() || bindings.is_empty() {
                    return Err(invalid());
                }
                defaults.insert(name, bindings);
            }
        }
        let mut entries = Vec::new();
        for (name, bindings) in defaults {
            let action = Action::named(&name).expect("Checked action");
            for text in bindings {
                let (code, mods) = parse(&text)?;
                if entries
                    .iter()
                    .any(|(boundCode, boundMods, _, _)| *boundCode == code && *boundMods == mods)
                {
                    return Err(invalid());
                }
                entries.push((code, mods, text, action));
            }
        }
        Ok(Self { entries })
    }
    pub fn action(&self, key: KeyEvent) -> Option<Action> {
        self.entries
            .iter()
            .find(|(boundCode, boundMods, _, _)| {
                *boundCode == key.code && *boundMods == key.modifiers
            })
            .map(|entry| entry.3)
    }
    pub fn hint(&self, locale: &Locale, actions: &[Action]) -> String {
        actions
            .iter()
            .filter_map(|action| {
                self.primary(*action)
                    .map(|key| format!("{key}: {}", locale.t(action.label())))
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }
    fn primary(&self, action: Action) -> Option<&str> {
        self.entries
            .iter()
            .find(|entry| entry.3 == action)
            .map(|entry| entry.2.as_str())
    }
    /// Every key with the action it starts, in the order of the key map.
    pub fn listed(&self, locale: &Locale) -> Vec<(String, String)> {
        self.entries
            .iter()
            .map(|(_, _, key, action)| (key.clone(), locale.t(action.label())))
            .collect()
    }
    /// The keys a person needs before reading help: one key each for
    /// sending, editing, the menu and leaving.
    pub fn essentials(&self, locale: &Locale) -> String {
        self.hint(
            locale,
            &[Action::Send, Action::Newline, Action::Menu, Action::Quit],
        )
    }
}
