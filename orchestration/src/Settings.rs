//! Edit the settings against the revision returned by the Host.
use ArmillaryClientCore::{
    Ports::{ClientPort, Command, SessionCommand},
    Transport::{Failure, Result},
    Wire::Decode,
};
use ArmillaryProtocol::{
    ApprovalMode, ApprovalModeUpdate, ModelControlContract, SessionMessageMode,
    SessionMessagesUpdate, SessionSettings, SessionSettingsUpdate, SessionSettingsView,
};
use serde_json::{Value, json};

pub enum Instructions {
    Clear,
    Set(String),
    Mode(String, Option<String>),
}
impl Instructions {
    pub fn Parse(Rest: &str) -> Option<Self> {
        let (First, After) = Rest
            .split_once(char::is_whitespace)
            .map_or((Rest, ""), |(First, After)| (First, After.trim()));
        match First {
            "Clear" if After.is_empty() => Some(Self::Clear),
            "Append" | "Replace" => Some(Self::Mode(
                First.into(),
                (!After.is_empty()).then(|| After.to_owned()),
            )),
            "" => None,
            _ => Some(Self::Set(Rest.trim().to_owned())),
        }
    }
    pub fn Apply(self, Update: &mut SessionSettingsUpdate) {
        match self {
            Self::Clear => Update.Instructions = None,
            Self::Set(Text) => Update.Instructions = Some(Text),
            Self::Mode(Mode, Text) => {
                Update.InstructionsMode = Mode;
                if Text.is_some() {
                    Update.Instructions = Text;
                }
            }
        }
    }
}

pub fn NextMode(Mode: ApprovalMode) -> ApprovalMode {
    match Mode {
        ApprovalMode::Ask => ApprovalMode::Auto,
        ApprovalMode::Auto => ApprovalMode::ApproveAll,
        ApprovalMode::ApproveAll => ApprovalMode::Plan,
        ApprovalMode::Plan => ApprovalMode::Ask,
    }
}
pub fn SetMode(Session: String, Mode: ApprovalMode) -> Command {
    Command::Session(SessionCommand::SetApprovalMode {
        Session,
        Update: ApprovalModeUpdate { Mode },
    })
}
pub fn SetMessages(Session: String, Mode: SessionMessageMode) -> Command {
    Command::Session(SessionCommand::SetMessages {
        Session,
        Update: SessionMessagesUpdate { Mode },
    })
}
pub async fn Publish(
    Client: &ClientPort,
    Session: &str,
    Change: impl FnOnce(&SessionSettingsView, &mut SessionSettingsUpdate) -> Result<()>,
) -> Result<Value> {
    let View: SessionSettingsView = Decode(
        &Client
            .Request(Command::Session(SessionCommand::Settings(Session.into())))
            .await?,
    )?;
    let mut Update = UpdateOf(&View.Settings);
    Change(&View, &mut Update)?;
    Client
        .Request(Command::Session(SessionCommand::PublishSettings {
            Session: Session.into(),
            Update,
        }))
        .await
}
pub async fn SetControl(
    Client: &ClientPort,
    Session: &str,
    Name: String,
    Value: String,
) -> Result<Value> {
    Publish(Client, Session, |View, Update| {
        if Value.trim().eq_ignore_ascii_case("Default") {
            Update.Controls.remove(&Name);
            return Ok(());
        }
        let Control = View
            .Controls
            .get(&Name)
            .ok_or_else(|| Failure::New("Controls.Unknown", &Name))?;
        let Parsed =
            ParseValue(Control, &Value).ok_or_else(|| Failure::New("Controls.Invalid", &Name))?;
        Update.Controls.insert(Name, Parsed);
        Ok(())
    })
    .await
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
        let Seed = Control(json!({"Kind":"Integer","Minimum":0.0,"Maximum":10.0,"Default":null}));
        assert_eq!(ParseValue(&Seed, "7"), Some(json!(7)));
        assert_eq!(ParseValue(&Seed, "7.5"), None);
        let Temperature = Control(json!({"Kind":"Number","Default":null}));
        assert_eq!(ParseValue(&Temperature, "0.3"), Some(json!(0.3)));
        let Stop = Control(json!({"Kind":"List","MaxItems":4,"Default":null}));
        assert_eq!(
            ParseValue(&Stop, "END\n\nSTOP"),
            Some(json!(["END", "STOP"]))
        );
    }
}
