use super::*;
impl App {
    pub(super) fn ResearchTextCommand(&mut self, Text: &str) -> Result<bool> {
        let Some(Action) =
            crate::Research::TerminalAction(Text, self.Session.as_deref(), &self.Locale)?
        else {
            return Ok(false);
        };
        if self.ResearchBusy {
            return Err(Failure::New(
                "Submission.Busy",
                "A research operation is already pending",
            ));
        }
        // The selected Session is captured before dispatch. A later UI switch
        // cannot retarget the operation or display its response in another Session.
        let Owner = self.Session.clone();
        self.Dialog = Dialog::Research;
        self.DialogScroll = 0;
        self.ResearchView = None;
        self.ResearchBusy = true;
        self.Notice = self.Locale.T(M::ResearchPending);
        let Client = self.Client.clone();
        let Scope = self.Scope.clone();
        self.Jobs.spawn(async move {
            let Result = crate::Research::Execute(&Client, Action, &Scope)
                .await
                .and_then(|Output| {
                    serde_json::to_value(Output)
                        .map_err(|Error| Failure::New("Protocol.Invalid", Error.to_string()))
                });
            Reply {
                Request: Request::Research(Owner),
                Result,
            }
        });
        self.ConsumeCommand(Text)?;
        Ok(true)
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[tokio::test]
    async fn LateResearchReplyDoesNotReplaceTheNewSessionView() {
        let Root = tempfile::tempdir().unwrap();
        let Token = Root.path().join("token");
        crate::Durable::ReplaceFile(&Token, b"Fixture").unwrap();
        let Client = ClientPort::ConnectRemote("http://127.0.0.1:1", &Token)
            .await
            .unwrap();
        let mut App = App::NewIn(
            Client,
            "en",
            "Host",
            "Fixture",
            Keys::Load(None).unwrap(),
            Root.path().join("drafts"),
            None,
        )
        .unwrap();
        App.Session = Some("new-session".into());
        App.Dialog = Dialog::Research;
        App.ResearchBusy = true;
        let View = crate::Research::View {
            Kind: crate::Research::ViewKind::Providers,
            Value: json!({"Providers":[]}),
        };
        App.Reply(Reply {
            Request: Request::Research(Some("old-session".into())),
            Result: Ok(serde_json::to_value(&View).unwrap()),
        })
        .unwrap();
        assert!(!App.ResearchBusy && App.ResearchView.is_none());
        App.Reply(Reply {
            Request: Request::Research(Some("new-session".into())),
            Result: Ok(serde_json::to_value(View).unwrap()),
        })
        .unwrap();
        assert!(App.ResearchView.is_some());
    }
}
