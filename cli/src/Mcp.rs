use crate::{
    Locale,
    Ports::{ClientPort, Command, HostCommand},
    Transport::{Failure, Result},
};
use clap::{ArgMatches, Command as Cli};
use serde_json::Value;
pub fn Cli(Locale: &Locale) -> Cli {
    crate::App::Arguments::Noun(Locale, "Mcp")
}
pub fn Validate(Value: &Value) -> Result<()> {
    ArmillaryProtocol::ValidateDocument(
        if Value.get("ServerId").is_some() {
            "McpDiscovery"
        } else {
            "McpConnectionList"
        },
        Value,
    )
    .map_err(|_| Failure::New("Protocol.Invalid", "Invalid MCP response"))
}
pub async fn Execute(Client: &ClientPort, Args: &ArgMatches) -> Result<Value> {
    let Command = match Args.subcommand() {
        Some(("List", _)) => Command::Host(HostCommand::McpConnections),
        Some(("Probe", Args)) => Command::Host(HostCommand::ProbeMcp(
            Args.get_one::<String>("Id").expect("required ID").clone(),
        )),
        _ => return Err(Failure::New("Argument.Command", "Unknown MCP operation")),
    };
    let Value = Client.Request(Command).await?;
    Validate(&Value)?;
    Ok(Value)
}
pub fn Format(Value: &Value, Locale: &Locale) -> Result<String> {
    Ok(crate::Views::Resources::Mcp(Value, Locale, None)?.Unstyled())
}
