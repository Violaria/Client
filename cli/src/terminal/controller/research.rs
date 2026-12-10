use super::*;
impl App {
    pub(super) fn researchTextCommand(&mut self, text: &str) -> Result<bool> {
        let Some(action) =
            crate::research::terminalAction(text, self.session.as_deref(), &self.locale)?
        else {
            return Ok(false);
        };
        if self.researchBusy {
            return Err(Failure::new(
                "submission.busy",
                "A research operation is already pending",
            ));
        }
        // The selected Session is captured before dispatch. A later UI switch
        // cannot retarget the operation or display its response in another Session.
        let owner = self.session.clone();
        self.dialog = Dialog::Research;
        self.dialogScroll = 0;
        self.researchView = None;
        self.researchBusy = true;
        self.notice = self.locale.t(M::ResearchPending);
        let client = self.client.clone();
        let scope = self.scope.clone();
        self.jobs.spawn(async move {
            let result = crate::research::execute(&client, action, &scope)
                .await
                .and_then(|output| {
                    serde_json::to_value(output)
                        .map_err(|error| Failure::new("protocol.invalid", error.to_string()))
                });
            Reply {
                request: Request::Research(owner),
                result,
            }
        });
        self.consumeCommand(text)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn lateResearchReplyDoesNotReplaceTheNewSessionView() {
        let root = tempfile::tempdir().unwrap();
        let token = root.path().join("token");
        std::fs::write(&token, "fixture").unwrap();
        std::fs::set_permissions(&token, std::os::unix::fs::PermissionsExt::from_mode(0o600))
            .unwrap();
        let client = ClientPort::remote("http://127.0.0.1:1", &token)
            .await
            .unwrap();
        let mut app = App::newIn(
            client,
            "en",
            "host",
            "fixture",
            Keys::load(None).unwrap(),
            root.path().join("drafts"),
            None,
        )
        .unwrap();
        app.session = Some("new-session".into());
        app.dialog = Dialog::Research;
        app.researchBusy = true;
        let view = crate::research::View {
            kind: crate::research::ViewKind::Providers,
            value: json!({"providers":[]}),
        };
        app.reply(Reply {
            request: Request::Research(Some("old-session".into())),
            result: Ok(serde_json::to_value(&view).unwrap()),
        })
        .unwrap();
        assert!(!app.researchBusy && app.researchView.is_none());
        app.reply(Reply {
            request: Request::Research(Some("new-session".into())),
            result: Ok(serde_json::to_value(view).unwrap()),
        })
        .unwrap();
        assert!(app.researchView.is_some());
    }
}
