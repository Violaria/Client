//! Permission rules: what a Host approves without asking, as `armillary
//! permission` and `/permissions` show and change them.
use crate::{
    Locale,
    messages::Message as M,
    ports::{ClientPort, Command, HostCommand},
    transport::{Failure, Result},
};
use armillaryProtocol::{PermissionRule, PermissionRuleCreate, PermissionRuleList};
use clap::ArgMatches;
use serde_json::Value;

pub async fn execute(client: &ClientPort, args: &ArgMatches) -> Result<Value> {
    match args.subcommand() {
        Some(("list", _)) => (),
        Some(("allow", args)) => {
            let request = PermissionRuleCreate {
                rule: rule(args)?,
                workspaceId: text(args, "workspace").unwrap_or_default().into(),
                sessionId: text(args, "session").map(str::to_owned),
            };
            client
                .request(Command::Host(HostCommand::AddPermissionRule(Box::new(
                    request,
                ))))
                .await?;
        }
        Some(("remove", args)) => {
            let id = text(args, "rule").unwrap_or_default().to_owned();
            client
                .request(Command::Host(HostCommand::RemovePermissionRule(id)))
                .await?;
        }
        _ => return Err(Failure::new("argument.command", "Unknown rule operation")),
    }
    client
        .request(Command::Host(HostCommand::PermissionRules))
        .await
}
fn text<'a>(args: &'a ArgMatches, name: &str) -> Option<&'a str> {
    args.get_one::<String>(name).map(String::as_str)
}
/// The rule the options describe. `--command` names a program and its
/// arguments, separated by spaces.
fn rule(args: &ArgMatches) -> Result<PermissionRule> {
    let mut words = text(args, "command")
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_owned);
    let program = words.next();
    let more = args.get_flag("more");
    if args.contains_id("command") && program.is_none() {
        return Err(Failure::new(
            "permissionRule.invalid",
            "The command is empty",
        ));
    }
    Ok(PermissionRule {
        tool: text(args, "tool").unwrap_or_default().into(),
        readOnly: args.get_flag("readOnly").then_some(true),
        arguments: program.is_some().then(|| words.collect()),
        more: (more && program.is_some()).then_some(true),
        program,
        path: text(args, "path").map(str::to_owned),
    })
}
/// What a rule covers, in words.
pub fn label(rule: &PermissionRule, locale: &Locale) -> String {
    if rule.readOnly == Some(true) {
        return locale.t(M::PermissionRuleReadOnly);
    }
    if let Some(program) = &rule.program {
        let mut words = vec![program.clone()];
        words.extend(rule.arguments.iter().flatten().map(|word| quoted(word)));
        if rule.arguments.is_none() || rule.more == Some(true) {
            words.push("…".into());
        }
        return words.join(" ");
    }
    match &rule.path {
        Some(path) => format!("{} {path}", rule.tool),
        None => locale.t(M::PermissionRuleTool { tool: &rule.tool }),
    }
}
fn quoted(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_alphanumeric() || "-_./:=@%+,".contains(c));
    if plain {
        word.into()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}
/// The rules a pending request suggests, in words.
pub fn suggestions(approval: &Value, locale: &Locale) -> Result<Vec<String>> {
    let Some(rules) = approval.get("suggestedRules") else {
        return Ok(vec![]);
    };
    let rules: Vec<PermissionRule> = crate::wire::decode(rules)?;
    Ok(rules.iter().map(|rule| label(rule, locale)).collect())
}
pub fn list(value: &Value) -> Result<PermissionRuleList> {
    armillaryProtocol::validate("PermissionRuleList", value)
        .map_err(|reason| Failure::new("protocol.invalid", reason))?;
    crate::wire::decode(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rulesReadAsWhatTheyCover() {
        let locale = Locale::new("zh-Hans").unwrap();
        for (value, text) in [
            (
                serde_json::json!({"tool":"Exec","program":"cargo","arguments":["test"],"more":true}),
                "cargo test …",
            ),
            (
                serde_json::json!({"tool":"Exec","program":"rm","arguments":["-r","a b"]}),
                "rm -r 'a b'",
            ),
            (
                serde_json::json!({"tool":"Edit","path":"src/**"}),
                "Edit src/**",
            ),
        ] {
            assert_eq!(
                label(&serde_json::from_value(value).unwrap(), &locale),
                text
            );
        }
    }
}
