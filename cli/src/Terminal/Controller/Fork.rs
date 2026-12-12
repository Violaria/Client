use super::*;
use ArmillaryClientOrchestration::Sessions::Fork;

impl App {
    pub(super) fn ForkSession(&mut self, Prompt: String) -> Result<()> {
        let Parent = self.SelectedSession()?;
        let Client = self.Client.clone();
        self.Jobs.spawn(async move {
            Reply {
                Request: Request::Fork,
                Result: Fork(&Client, Parent, Prompt).await,
            }
        });
        Ok(())
    }
}
