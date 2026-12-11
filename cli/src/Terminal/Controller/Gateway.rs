use super::*;
use crate::{Ports::GatewayCommand, Registry::GatewayOperation};

// This buffer is deliberately separate from Editor/DraftStore and command history.
#[derive(Default)]
pub(crate) struct SecretInput {
    pub Reference: String,
    pub Expected: u64,
    pub Operation: String,
    Value: String,
}
impl SecretInput {
    fn Insert(&mut self, Text: &str) -> Result<()> {
        if self.Value.len() + Text.len() > 16384 || Text.chars().any(char::is_control) {
            return Err(Failure::New("Secret.Input", "Invalid credential input"));
        }
        self.Value.push_str(Text);
        Ok(())
    }
}
impl App {
    pub(super) fn GatewayTextCommand(&mut self, Text: &str) -> Result<bool> {
        let Args: Vec<_> = Text.split_whitespace().collect();
        if !matches!(Args.first(), Some(&"/gateway" | &"/credential")) {
            return Ok(false);
        }
        if self.GatewayBusy {
            return Err(Failure::New(
                "Gateway.Pending",
                "Gateway operation is pending",
            ));
        }
        let Number = |Text: &str| {
            Text.parse::<u64>()
                .map_err(|_| Failure::New("Argument.Number", "Invalid revision"))
        };
        let Command = match Args.as_slice() {
            ["/gateway"] => {
                self.GatewayView = None;
                None
            }
            ["/gateway", "List", Kind] => Some(crate::Gateway::List(Kind, 50, None)?),
            ["/gateway", "List", Kind, After] => Some(crate::Gateway::List(Kind, 50, Some(After))?),
            ["/gateway", "Get", Kind, Id, Revision] => {
                Some(crate::Gateway::Get(Kind, Id, Number(Revision)?)?)
            }
            ["/gateway", "Publish", Kind, File, Expected, Operation] => {
                Some(crate::Gateway::Publication(
                    Kind,
                    crate::Gateway::ReadConfiguration(File)?,
                    Number(Expected)?,
                    Operation,
                )?)
            }
            [
                "/gateway",
                Mode @ ("Status" | "Health" | "Probe" | "Roster"),
                Id,
                Revision @ ..,
            ] if Revision.len() <= 1 => {
                let Operation = match *Mode {
                    "Status" => GatewayOperation::InstancesStatus,
                    "Health" => GatewayOperation::HealthRead,
                    "Probe" => GatewayOperation::InstancesProbe,
                    _ => GatewayOperation::RostersList,
                };
                let mut Input = json!({"Instance":{"Id":Id}});
                if let [Revision] = Revision {
                    Input["Instance"]["Revision"] = json!(Number(Revision)?);
                }
                if *Mode == "Roster" {
                    Input["Limit"] = json!(50);
                }
                Some(GatewayCommand { Operation, Input })
            }
            ["/credential", "Get", Reference] => Some(GatewayCommand {
                Operation: GatewayOperation::CredentialsStatus,
                Input: json!({"SecretRef":Reference}),
            }),
            ["/credential", "Set", Reference, Expected, Operation] => {
                let Expected = Number(Expected)?;
                if !Reference.starts_with("managed:") {
                    return Err(Failure::New(
                        "Secret.ReadOnly",
                        "External credentials are read only",
                    ));
                }
                self.GatewaySecret = SecretInput {
                    Reference: (*Reference).into(),
                    Expected,
                    Operation: (*Operation).into(),
                    Value: String::new(),
                };
                self.Dialog = Dialog::GatewaySecret;
                self.ConsumeCommand(Text)?;
                return Ok(true);
            }
            ["/gateway", "Usage", From, Until, After, Filters @ ..] => {
                let Args = [
                    "Gateway", "Usage", "--From", From, "--Until", Until, "--After", After,
                ];
                let Matches = crate::Gateway::Cli(&self.Locale)
                    .try_get_matches_from(Args.into_iter().chain(Filters.iter().copied()))
                    .map_err(|_| {
                        Failure::New("Argument.Command", "Invalid gateway usage filter")
                    })?;
                Some(crate::Gateway::Usage(
                    Matches
                        .subcommand_matches("Usage")
                        .expect("usage arguments"),
                )?)
            }
            _ => return Err(Failure::New("Terminal.Command", "Invalid gateway command")),
        };
        self.Dialog = Dialog::Gateway;
        self.DialogScroll = 0;
        if let Some(Command) = Command {
            self.GatewayBusy = true;
            let Client = self.Client.clone();
            self.Jobs.spawn(async move {
                Reply {
                    Request: Request::Gateway,
                    Result: crate::Gateway::Send(&Client, Command).await,
                }
            });
        }
        self.ConsumeCommand(Text)?;
        Ok(true)
    }
    pub(super) fn SecretPaste(&mut self, Text: &str) -> Result<()> {
        self.GatewaySecret.Insert(Text)
    }
    pub(super) fn SecretKey(&mut self, Key: KeyEvent) -> Result<bool> {
        match Key.code {
            KeyCode::Esc => {
                self.GatewaySecret.Value.clear();
                self.Dialog = Dialog::None;
            }
            KeyCode::Char('c') if Key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.GatewaySecret.Value.clear();
                self.Dialog = Dialog::None;
            }
            KeyCode::Backspace => {
                self.GatewaySecret.Value.pop();
            }
            KeyCode::Enter
                if Key.modifiers.is_empty()
                    && !self.GatewayBusy
                    && self.PasteUntil.is_none_or(|Until| Instant::now() >= Until) =>
            {
                let Value = std::mem::take(&mut self.GatewaySecret.Value);
                if Value.is_empty() || Value.trim() != Value {
                    return Err(Failure::New("Secret.Input", "Invalid credential input"));
                }
                self.GatewayBusy = true;
                self.Dialog = Dialog::Gateway;
                self.GatewayView = None;
                self.Notice = self.Locale.T(M::GatewayPending);
                self.Spawn(Request::GatewaySecret, Command::Gateway(GatewayCommand{Operation:GatewayOperation::CredentialsWrite,Input:json!({
                    "SecretRef":self.GatewaySecret.Reference,"OperationId":self.GatewaySecret.Operation,"ExpectedRevision":self.GatewaySecret.Expected,"Value":Value
                })}));
            }
            KeyCode::Char(Character) if !Key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.GatewaySecret.Insert(&Character.to_string())?
            }
            _ => {}
        }
        Ok(false)
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[tokio::test]
    async fn CredentialModalNeverChangesOrPersistsTheComposerAndClearsOnCancel() {
        let Temp = tempfile::tempdir().unwrap();
        let Token = Temp.path().join("token");
        crate::Durable::ReplaceFile(&Token, b"Fixture").unwrap();
        let Client = ClientPort::ConnectRemote("http://127.0.0.1:1", &Token)
            .await
            .unwrap();
        let mut App = App::NewIn(
            Client,
            "en",
            "Test",
            "Fixture",
            Keys::Load(None).unwrap(),
            Temp.path().join("drafts"),
            None,
        )
        .unwrap();
        App.GatewayTextCommand("/credential Set managed:test 0 stable-operation")
            .unwrap();
        App.SecretPaste("private-value-never-drafted").unwrap();
        App.Key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE))
            .unwrap();
        App.Persist().unwrap();
        assert!(App.Editor.Buffer.Text.is_empty());
        assert!(App.Draft.History.is_empty());
        assert!(
            !serde_json::to_string(&App.Draft)
                .unwrap()
                .contains("private-value")
        );
        App.Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
            .unwrap();
        assert!(App.GatewaySecret.Value.is_empty());
        assert!(matches!(App.Dialog, Dialog::None));
        assert_eq!(App.GatewaySecret.Operation, "stable-operation");
        assert!(App.SecretPaste("bad\nvalue").is_err());
    }
}
