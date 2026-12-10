use super::*;
impl App {
    pub(super) fn modelEditorCommand(&mut self, text: &str) -> Result<bool> {
        if text != "/draft" && !text.starts_with("/draft ") && !text.starts_with("/draft\n") {
            return Ok(false);
        }
        if self.modelEditorBusy {
            return Err(Failure::new("recipe_editor.busy", "Model editor is busy"));
        }
        self.dialog = Dialog::ModelEditor;
        self.dialogScroll = 0;
        if text == "/draft" {
            self.dialog = Dialog::DraftKinds;
            self.selected = 0;
            self.draftKind = None;
            self.modelEditorView = None;
        } else {
            let action = crate::ModelEditor::terminal(text, &self.locale)?;
            let client = self.client.clone();
            let scope = self.scope.clone();
            let directory = self
                .directory
                .parent()
                .expect("state parent")
                .join("model-drafts");
            self.modelEditorBusy = true;
            self.jobs.spawn(async move {
                Reply {
                    request: Request::ModelEditor,
                    result: crate::ModelEditor::execute(&client, &scope, &directory, action).await,
                }
            });
        }
        self.consumeCommand(text)?;
        Ok(true)
    }
}

impl App {
    pub(super) fn draftChoiceKey(&mut self, code: KeyCode) -> Result<()> {
        let kinds = crate::ModelEditor::KIND_NAMES;
        let atKinds = matches!(self.dialog, Dialog::DraftKinds);
        let count = if atKinds {
            kinds.len() + 1
        } else {
            self.draftObjects.len()
        };
        match code {
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected = (self.selected + 1).min(count.saturating_sub(1)),
            KeyCode::Enter if self.selected < count => {
                if atKinds && self.selected == kinds.len() {
                    self.modelEditorCommand("/draft get")?;
                } else if atKinds {
                    let kind = kinds[self.selected];
                    self.draftKind = Some(self.selected);
                    self.draftEpoch = self.draftEpoch.wrapping_add(1);
                    let epoch = self.draftEpoch;
                    let client = self.client.clone();
                    self.dialog = Dialog::DraftObjects;
                    self.draftObjects.clear();
                    self.selected = 0;
                    self.jobs.spawn(async move {
                        let result = crate::App::Configuration::list(&client, kind, false)
                            .await
                            .and_then(|list| {
                                let rows = list.as_array().ok_or_else(|| {
                                    Failure::new("protocol.invalid", "Expected configuration list")
                                })?;
                                let refs = rows
                                    .iter()
                                    .map(|row| json!({"id":row["id"],"revision":row["revision"]}))
                                    .collect();
                                Ok(Value::Array(refs))
                            });
                        Reply {
                            request: Request::DraftObjects(epoch),
                            result,
                        }
                    });
                } else if let Some(index) = self.draftKind {
                    let object = &self.draftObjects[self.selected];
                    self.modelEditorCommand(&format!(
                        "/draft begin {} {} {}",
                        kinds[index], object.id, object.revision
                    ))?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}
