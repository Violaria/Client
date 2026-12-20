use super::*;
use ArmillaryClientOrchestration::Sessions::Fork;

impl App {
    /// Forks the selected Session at its latest message, sending `prompt` to
    /// the fork when there is one; `open` shows the fork once it exists.
    pub(super) fn ForkSession(&mut self, Prompt: String, Open: bool) -> Result<()> {
        let Parent = self.SelectedSession()?;
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            Reply {
                Request: Request::Fork(Open),
                Result: Fork(&Client, Parent, Prompt).await,
            }
        });
        Ok(())
    }
}
