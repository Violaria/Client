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
    fn Named(Name: &str) -> Option<Self> {
        Some(match Name {
            "Send" => Self::Send,
            "Newline" => Self::Newline,
            "Menu" => Self::Menu,
            "Inputs" => Self::Inputs,
            "Quit" => Self::Quit,
            "Clear" => Self::Clear,
            "Cancel" => Self::Cancel,
            "Previous" => Self::Previous,
            "Next" => Self::Next,
            "Undo" => Self::Undo,
            "Redo" => Self::Redo,
            "Retry" => Self::Retry,
            "Follow" => Self::Follow,
            "Reasoning" => Self::Reasoning,
            "Workbench" => Self::Workbench,
            _ => return None,
        })
    }
    fn Label(self) -> M<'static> {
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
    Entries: Vec<(KeyCode, KeyModifiers, String, Action)>,
}
fn Invalid() -> Failure {
    Failure::New("Terminal.Keys", "Invalid or conflicting key map")
}
fn Parse(Key: &str) -> Result<(KeyCode, KeyModifiers)> {
    let Lowered = Key.to_ascii_lowercase();
    let mut Parts = Lowered.split('+');
    let First = Parts.next().ok_or_else(Invalid)?;
    let (Mods, Last) = if let Some(Last) = Parts.next() {
        if Parts.next().is_some() {
            return Err(Invalid());
        }
        (
            match First {
                "ctrl" => KeyModifiers::CONTROL,
                "alt" => KeyModifiers::ALT,
                "shift" if Last == "enter" => KeyModifiers::SHIFT,
                _ => return Err(Invalid()),
            },
            Last,
        )
    } else {
        (KeyModifiers::NONE, First)
    };
    let Code = if Last == "enter" {
        KeyCode::Enter
    } else if let Some(Digits) = Last.strip_prefix('f').filter(|Digits| !Digits.is_empty()) {
        let Number = Digits.parse::<u8>().map_err(|_| Invalid())?;
        if !(1..=12).contains(&Number) {
            return Err(Invalid());
        }
        KeyCode::F(Number)
    } else {
        let mut Chars = Last.chars();
        let Character = Chars.next().ok_or_else(Invalid)?;
        if Chars.next().is_some() || !Character.is_ascii_lowercase() || Mods.is_empty() {
            return Err(Invalid());
        }
        KeyCode::Char(Character)
    };
    if matches!(Code, KeyCode::F(1 | 2 | 6 | 7))
        || matches!(
            (Code, Mods),
            (KeyCode::Char('i' | 'j' | 'm' | 'h'), KeyModifiers::CONTROL)
        )
    {
        return Err(Invalid());
    }
    Ok((Code, Mods))
}
/// The key map before any change.
pub(super) const DefaultBindings: &str = include_str!("../../../examples/terminal-keys.json");
impl Keys {
    pub fn Load(Path: Option<&Path>) -> Result<Self> {
        let mut Defaults: BTreeMap<String, Vec<String>> =
            serde_json::from_str(DefaultBindings).expect("Default bindings");
        if let Some(Path) = Path {
            let Written: BTreeMap<String, Vec<String>> =
                serde_json::from_slice(&std::fs::read(Path).map_err(|_| Invalid())?)
                    .map_err(|_| Invalid())?;
            // An action is named however its capital is written.
            let Overrides: BTreeMap<String, Vec<String>> = Written
                .into_iter()
                .map(|(Name, Bindings)| {
                    let mut Letters = Name.chars();
                    let Capital = Letters.next().map(|Letter| Letter.to_ascii_uppercase());
                    (Capital.into_iter().chain(Letters).collect(), Bindings)
                })
                .collect();
            // Earlier key files could assign these newly introduced shortcuts to other actions.
            // An explicit assignment takes precedence over a newly introduced default.
            for Action in ["Newline", "Menu", "Inputs", "Clear", "Follow", "Workbench"] {
                if !Overrides.contains_key(Action) {
                    let Assigned = Overrides.values().flatten();
                    Defaults
                        .get_mut(Action)
                        .expect("Default action")
                        .retain(|Key| {
                            !Assigned
                                .clone()
                                .any(|Other| Other.eq_ignore_ascii_case(Key))
                        });
                }
            }
            for (Name, Bindings) in Overrides {
                if Action::Named(&Name).is_none() || Bindings.is_empty() {
                    return Err(Invalid());
                }
                Defaults.insert(Name, Bindings);
            }
        }
        let mut Entries = Vec::new();
        for (Name, Bindings) in Defaults {
            let Action = Action::Named(&Name).expect("Checked action");
            for Text in Bindings {
                let (Code, Mods) = Parse(&Text)?;
                if Entries
                    .iter()
                    .any(|(BoundCode, BoundMods, _, _)| *BoundCode == Code && *BoundMods == Mods)
                {
                    return Err(Invalid());
                }
                Entries.push((Code, Mods, Text, Action));
            }
        }
        Ok(Self { Entries })
    }
    pub fn Action(&self, Key: KeyEvent) -> Option<Action> {
        self.Entries
            .iter()
            .find(|(BoundCode, BoundMods, _, _)| {
                *BoundCode == Key.code && *BoundMods == Key.modifiers
            })
            .map(|Entry| Entry.3)
    }
    pub fn Hint(&self, Locale: &Locale, Actions: &[Action]) -> String {
        Actions
            .iter()
            .filter_map(|Action| {
                self.Primary(*Action)
                    .map(|Key| format!("{Key}: {}", Locale.T(Action.Label())))
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }
    pub(super) fn Primary(&self, Action: Action) -> Option<&str> {
        self.Entries
            .iter()
            .find(|Entry| Entry.3 == Action)
            .map(|Entry| Entry.2.as_str())
    }
    /// Every key with the action it starts, in the order of the key map.
    pub fn Listed(&self, Locale: &Locale) -> Vec<(String, String)> {
        self.Entries
            .iter()
            .map(|(_, _, Key, Action)| (Key.clone(), Locale.T(Action.Label())))
            .collect()
    }
    /// The keys a person needs before reading help: one key each for
    /// sending, editing, the menu and leaving.
    pub fn Essentials(&self, Locale: &Locale) -> String {
        self.Hint(
            Locale,
            &[Action::Send, Action::Newline, Action::Menu, Action::Quit],
        )
    }
}
