use super::*;
impl App {
    pub(super) fn mcpTextCommand(&mut self, text: &str) -> Result<bool> {
        let args: Vec<_> = text.split_whitespace().collect();
        if args.first() != Some(&"/mcp") {
            return Ok(false);
        }
        if self.mcpBusy {
            return Err(Failure::new("mcp.pending", "An MCP operation is pending"));
        }
        let command = match args.as_slice() {
            ["/mcp"] | ["/mcp", "list"] => Command::Host(HostCommand::McpConnections),
            ["/mcp", "probe", id] => Command::Host(HostCommand::ProbeMcp((*id).into())),
            _ => return Err(Failure::new("terminal.command", "Invalid MCP command")),
        };
        self.dialog = Dialog::Mcp;
        self.dialogScroll = 0;
        self.mcpView = None;
        self.mcpBusy = true;
        self.notice = self.locale.t(M::McpPending);
        self.spawn(Request::Mcp, command);
        self.consumeCommand(text)?;
        Ok(true)
    }
}
