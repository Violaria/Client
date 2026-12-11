use super::*;
impl App {
    pub(super) fn McpTextCommand(&mut self, Text: &str) -> Result<bool> {
        let Args: Vec<_> = Text.split_whitespace().collect();
        if Args.first() != Some(&"/mcp") {
            return Ok(false);
        }
        if self.McpBusy {
            return Err(Failure::New("Mcp.Pending", "An MCP operation is pending"));
        }
        let Command = match Args.as_slice() {
            ["/mcp"] | ["/mcp", "List"] => Command::Host(HostCommand::McpConnections),
            ["/mcp", "Probe", Id] => Command::Host(HostCommand::ProbeMcp((*Id).into())),
            _ => return Err(Failure::New("Terminal.Command", "Invalid MCP command")),
        };
        self.Dialog = Dialog::Mcp;
        self.DialogScroll = 0;
        self.McpView = None;
        self.McpBusy = true;
        self.Notice = self.Locale.T(M::McpPending);
        self.Spawn(Request::Mcp, Command);
        self.ConsumeCommand(Text)?;
        Ok(true)
    }
}
