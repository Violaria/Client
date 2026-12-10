use crate::{
    Locale,
    ports::{ClientPort, Command, HostCommand},
    transport::{Failure, Result},
};
use clap::{ArgMatches, Command as Cli};
use serde_json::Value;
pub fn cli(locale: &Locale) -> Cli {
    crate::app::arguments::noun(locale, "mcp")
}
pub fn validate(value: &Value) -> Result<()> {
    armillaryProtocol::validate(
        if value.get("serverId").is_some() {
            "McpDiscovery"
        } else {
            "McpConnectionList"
        },
        value,
    )
    .map_err(|_| Failure::new("protocol.invalid", "Invalid MCP response"))
}
pub async fn execute(client: &ClientPort, args: &ArgMatches) -> Result<Value> {
    let command = match args.subcommand() {
        Some(("list", _)) => Command::Host(HostCommand::McpConnections),
        Some(("probe", args)) => Command::Host(HostCommand::ProbeMcp(
            args.get_one::<String>("id").expect("required ID").clone(),
        )),
        _ => return Err(Failure::new("argument.command", "Unknown MCP operation")),
    };
    let value = client.request(command).await?;
    validate(&value)?;
    Ok(value)
}
pub fn format(value: &Value, locale: &Locale) -> Result<String> {
    Ok(crate::views::resources::mcp(value, locale, None)?.unstyled())
}
