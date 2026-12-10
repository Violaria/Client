use super::*;
use crate::{ports::GatewayCommand, registry::GatewayOperation};

// This buffer is deliberately separate from Editor/DraftStore and command history.
#[derive(Default)]
pub(crate) struct SecretInput {
    pub reference: String,
    pub expected: u64,
    pub operation: String,
    value: String,
}
impl SecretInput {
    fn insert(&mut self, text: &str) -> Result<()> {
        if self.value.len() + text.len() > 16384 || text.chars().any(char::is_control) {
            return Err(Failure::new("secret.input", "Invalid credential input"));
        }
        self.value.push_str(text);
        Ok(())
    }
}
impl App {
    pub(super) fn gatewayTextCommand(&mut self, text: &str) -> Result<bool> {
        let args: Vec<_> = text.split_whitespace().collect();
        if !matches!(args.first(), Some(&"/gateway" | &"/credential")) {
            return Ok(false);
        }
        if self.gatewayBusy {
            return Err(Failure::new(
                "gateway.pending",
                "Gateway operation is pending",
            ));
        }
        let number = |text: &str| {
            text.parse::<u64>()
                .map_err(|_| Failure::new("argument.number", "Invalid revision"))
        };
        let command = match args.as_slice() {
            ["/gateway"] => {
                self.gatewayView = None;
                None
            }
            ["/gateway", "list", kind] => Some(crate::gateway::list(kind, 50, None)?),
            ["/gateway", "list", kind, after] => Some(crate::gateway::list(kind, 50, Some(after))?),
            ["/gateway", "get", kind, id, revision] => {
                Some(crate::gateway::get(kind, id, number(revision)?)?)
            }
            ["/gateway", "publish", kind, file, expected, operation] => {
                Some(crate::gateway::publication(
                    kind,
                    crate::gateway::readConfiguration(file)?,
                    number(expected)?,
                    operation,
                )?)
            }
            [
                "/gateway",
                mode @ ("status" | "health" | "probe" | "roster"),
                id,
                revision,
            ] => {
                let operation = match *mode {
                    "status" => GatewayOperation::InstancesStatus,
                    "health" => GatewayOperation::HealthRead,
                    "probe" => GatewayOperation::InstancesProbe,
                    _ => GatewayOperation::RostersList,
                };
                let mut input = json!({"instance":{"id":id,"revision":number(revision)?}});
                if *mode == "roster" {
                    input["limit"] = json!(50);
                }
                Some(GatewayCommand { operation, input })
            }
            ["/credential", "get", reference] => Some(GatewayCommand {
                operation: GatewayOperation::CredentialsStatus,
                input: json!({"secretRef":reference}),
            }),
            ["/credential", "set", reference, expected, operation] => {
                let expected = number(expected)?;
                if !reference.starts_with("managed:") {
                    return Err(Failure::new(
                        "secret.readOnly",
                        "External credentials are read only",
                    ));
                }
                self.gatewaySecret = SecretInput {
                    reference: (*reference).into(),
                    expected,
                    operation: (*operation).into(),
                    value: String::new(),
                };
                self.dialog = Dialog::GatewaySecret;
                self.consumeCommand(text)?;
                return Ok(true);
            }
            ["/gateway", "usage", from, until, after, filters @ ..] => {
                let args = [
                    "gateway", "usage", "--from", from, "--until", until, "--after", after,
                ];
                let matches = crate::gateway::cli(&self.locale)
                    .try_get_matches_from(args.into_iter().chain(filters.iter().copied()))
                    .map_err(|_| {
                        Failure::new("argument.command", "Invalid gateway usage filter")
                    })?;
                Some(crate::gateway::usage(
                    matches
                        .subcommand_matches("usage")
                        .expect("usage arguments"),
                )?)
            }
            _ => return Err(Failure::new("terminal.command", "Invalid gateway command")),
        };
        self.dialog = Dialog::Gateway;
        self.dialogScroll = 0;
        if let Some(command) = command {
            self.gatewayBusy = true;
            self.spawn(Request::Gateway, Command::Gateway(command));
        }
        self.consumeCommand(text)?;
        Ok(true)
    }
    pub(super) fn secretPaste(&mut self, text: &str) -> Result<()> {
        self.gatewaySecret.insert(text)
    }
    pub(super) fn secretKey(&mut self, key: KeyEvent) -> Result<bool> {
        match key.code {
            KeyCode::Esc => {
                self.gatewaySecret.value.clear();
                self.dialog = Dialog::None;
            }
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.gatewaySecret.value.clear();
                self.dialog = Dialog::None;
            }
            KeyCode::Backspace => {
                self.gatewaySecret.value.pop();
            }
            KeyCode::Enter
                if key.modifiers.is_empty()
                    && !self.gatewayBusy
                    && self.pasteUntil.is_none_or(|until| Instant::now() >= until) =>
            {
                let value = std::mem::take(&mut self.gatewaySecret.value);
                if value.is_empty() || value.trim() != value {
                    return Err(Failure::new("secret.input", "Invalid credential input"));
                }
                self.gatewayBusy = true;
                self.dialog = Dialog::Gateway;
                self.gatewayView = None;
                self.notice = self.locale.t(M::GatewayPending);
                self.spawn(Request::GatewaySecret, Command::Gateway(GatewayCommand{operation:GatewayOperation::CredentialsWrite,input:json!({
                    "secretRef":self.gatewaySecret.reference,"operationId":self.gatewaySecret.operation,"expectedRevision":self.gatewaySecret.expected,"value":value
                })}));
            }
            KeyCode::Char(character) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.gatewaySecret.insert(&character.to_string())?
            }
            _ => {}
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn credentialModalNeverChangesOrPersistsTheComposerAndClearsOnCancel() {
        let temp = tempfile::tempdir().unwrap();
        let token = temp.path().join("token");
        std::fs::write(&token, "fixture").unwrap();
        std::fs::set_permissions(&token, std::os::unix::fs::PermissionsExt::from_mode(0o600))
            .unwrap();
        let client = ClientPort::remote("http://127.0.0.1:1", &token)
            .await
            .unwrap();
        let mut app = App::newIn(
            client,
            "en",
            "test",
            "fixture",
            Keys::load(None).unwrap(),
            temp.path().join("drafts"),
            None,
        )
        .unwrap();
        app.gatewayTextCommand("/credential set managed:test 0 stable-operation")
            .unwrap();
        app.secretPaste("private-value-never-drafted").unwrap();
        app.key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE))
            .unwrap();
        app.persist().unwrap();
        assert!(app.editor.buffer.text.is_empty());
        assert!(app.draft.history.is_empty());
        assert!(
            !serde_json::to_string(&app.draft)
                .unwrap()
                .contains("private-value")
        );
        app.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
            .unwrap();
        assert!(app.gatewaySecret.value.is_empty());
        assert!(matches!(app.dialog, Dialog::None));
        assert_eq!(app.gatewaySecret.operation, "stable-operation");
        assert!(app.secretPaste("bad\nvalue").is_err());
    }
}
