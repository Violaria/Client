use super::*;
impl App {
    pub(super) fn ModelEditorCommand(&mut self, Text: &str) -> Result<bool> {
        if Text != "/draft" && !Text.starts_with("/draft ") && !Text.starts_with("/draft\n") {
            return Ok(false);
        }
        if self.ModelEditorBusy {
            return Err(Failure::New("RecipeEditor.Busy", "Model editor is busy"));
        }
        self.Dialog = Dialog::ModelEditor;
        self.DialogScroll = 0;
        if Text == "/draft" {
            self.Dialog = Dialog::DraftKinds;
            self.Selected = 0;
            self.DraftKind = None;
            self.ModelEditorView = None;
        } else {
            let Action = crate::ModelEditor::Terminal(Text, &self.Locale)?;
            let Client = self.Client.clone();
            let Scope = self.Scope.clone();
            let Directory = self
                .Directory
                .parent()
                .expect("state parent")
                .join("model-drafts");
            self.ModelEditorBusy = true;
            self.Jobs.spawn(async move {
                Reply {
                    Request: Request::ModelEditor,
                    Result: crate::ModelEditor::Execute(&Client, &Scope, &Directory, Action).await,
                }
            });
        }
        self.ConsumeCommand(Text)?;
        Ok(true)
    }
}

impl App {
    pub(super) fn DraftChoiceKey(&mut self, Code: KeyCode) -> Result<()> {
        let Kinds = crate::ModelEditor::KindNameTable;
        let AtKinds = matches!(self.Dialog, Dialog::DraftKinds);
        let Count = if AtKinds {
            Kinds.len() + 1
        } else {
            self.DraftObjects.len()
        };
        match Code {
            KeyCode::Up => self.Selected = self.Selected.saturating_sub(1),
            KeyCode::Down => self.Selected = (self.Selected + 1).min(Count.saturating_sub(1)),
            KeyCode::Enter if self.Selected < Count => {
                if AtKinds && self.Selected == Kinds.len() {
                    self.ModelEditorCommand("/draft Get")?;
                } else if AtKinds {
                    let Kind = Kinds[self.Selected];
                    self.DraftKind = Some(self.Selected);
                    self.DraftEpoch = self.DraftEpoch.wrapping_add(1);
                    let Epoch = self.DraftEpoch;
                    let Client = self.Client.clone();
                    self.Dialog = Dialog::DraftObjects;
                    self.DraftObjects.clear();
                    self.Selected = 0;
                    self.Jobs.spawn(async move {
                        let Result = crate::App::Configuration::List(&Client, Kind, false)
                            .await
                            .and_then(|List| {
                                let Rows = List.as_array().ok_or_else(|| {
                                    Failure::New("Protocol.Invalid", "Expected configuration list")
                                })?;
                                let Refs = Rows
                                    .iter()
                                    .map(|Row| json!({"Id":Row["Id"],"Revision":Row["Revision"]}))
                                    .collect();
                                Ok(Value::Array(Refs))
                            });
                        Reply {
                            Request: Request::DraftObjects(Epoch),
                            Result,
                        }
                    });
                } else if let Some(Index) = self.DraftKind {
                    let Object = &self.DraftObjects[self.Selected];
                    self.ModelEditorCommand(&format!(
                        "/draft Begin {} {} {}",
                        Kinds[Index], Object.Id, Object.Revision
                    ))?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}
