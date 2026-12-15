//! Permission rules: what a Host approves without asking, as `armillary
//! permission` and `/permissions` show and change them.
use crate::{
    Locale,
    Messages::Message as M,
    Ports::{ClientPort, Command, HostCommand},
    Transport::{Failure, Result},
};
use ArmillaryProtocol::{PermissionRule, PermissionRuleCreate, PermissionRuleList};
use clap::ArgMatches;
use serde_json::Value;

pub async fn Execute(Client: &ClientPort, Args: &ArgMatches) -> Result<Value> {
    match Args.subcommand() {
        Some(("List", _)) => (),
        Some(("Allow", Args)) => {
            let Request = PermissionRuleCreate {
                Rule: Rule(Args)?,
                WorkspaceId: Text(Args, "Workspace")
                    .ok_or_else(|| Failure::New("PermissionRule.Invalid", "Missing Workspace"))?
                    .into(),
                SessionId: Text(Args, "Session").map(str::to_owned),
            };
            Client
                .Request(Command::Host(HostCommand::AddPermissionRule(Box::new(
                    Request,
                ))))
                .await?;
        }
        Some(("Remove", Args)) => {
            let Id = Text(Args, "Rule")
                .ok_or_else(|| Failure::New("PermissionRule.Invalid", "Missing Rule"))?
                .to_owned();
            Client
                .Request(Command::Host(HostCommand::RemovePermissionRule(Id)))
                .await?;
        }
        _ => return Err(Failure::New("Argument.Command", "Unknown rule operation")),
    }
    Client
        .Request(Command::Host(HostCommand::PermissionRules))
        .await
}
fn Text<'a>(Args: &'a ArgMatches, Name: &str) -> Option<&'a str> {
    Args.get_one::<String>(Name).map(String::as_str)
}
/// The rule the options describe. `--command` names a program and its
/// arguments, separated by spaces.
fn Rule(Args: &ArgMatches) -> Result<PermissionRule> {
    let mut Words = Text(Args, "Command")
        .into_iter()
        .flat_map(str::split_whitespace)
        .map(str::to_owned);
    let Program = Words.next();
    let More = Args.get_flag("More");
    if Args.contains_id("Command") && Program.is_none() {
        return Err(Failure::New(
            "PermissionRule.Invalid",
            "The command is empty",
        ));
    }
    Ok(PermissionRule {
        Tool: Text(Args, "Tool")
            .ok_or_else(|| Failure::New("PermissionRule.Invalid", "Missing Tool"))?
            .into(),
        ReadOnly: Args.get_flag("ReadOnly").then_some(true),
        Arguments: Program.is_some().then(|| Words.collect()),
        More: (More && Program.is_some()).then_some(true),
        Program,
        Path: Text(Args, "Path").map(str::to_owned),
        Device: Text(Args, "Device").map(str::to_owned),
        Recipients: Args
            .try_get_many::<String>("Recipient")
            .ok()
            .flatten()
            .map(|Patterns| Patterns.cloned().collect()),
    })
}
/// What a rule covers, in words, with the device it applies to.
pub fn Label(Rule: &PermissionRule, Locale: &Locale) -> String {
    let Covered = Covers(Rule, Locale);
    match &Rule.Device {
        Some(Device) => Locale.T(M::PermissionRuleOnDevice {
            Rule: &Covered,
            Device,
        }),
        None => Covered,
    }
}
fn Covers(Rule: &PermissionRule, Locale: &Locale) -> String {
    if Rule.ReadOnly == Some(true) {
        return Locale.T(M::PermissionRuleReadOnly);
    }
    if let Some(Program) = &Rule.Program {
        let mut Words = vec![Program.clone()];
        Words.extend(Rule.Arguments.iter().flatten().map(|Word| Quoted(Word)));
        if Rule.Arguments.is_none() || Rule.More == Some(true) {
            Words.push("…".into());
        }
        return Words.join(" ");
    }
    if let Some(Recipients) = &Rule.Recipients {
        return Locale.T(M::PermissionRuleRecipients {
            Tool: &Rule.Tool,
            Recipients: &Recipients.join(", "),
        });
    }
    match &Rule.Path {
        Some(Path) => format!("{} {Path}", Rule.Tool),
        None => Locale.T(M::PermissionRuleTool { Tool: &Rule.Tool }),
    }
}
fn Quoted(Word: &str) -> String {
    let Plain = !Word.is_empty()
        && Word
            .chars()
            .all(|C| C.is_alphanumeric() || "-_./:=@%+,".contains(C));
    if Plain {
        Word.into()
    } else {
        format!("'{}'", Word.replace('\'', "'\\''"))
    }
}
/// The rules a pending request suggests, in words.
pub fn Suggestions(Approval: &Value, Locale: &Locale) -> Result<Vec<String>> {
    let Some(Rules) = Approval.get("SuggestedRules") else {
        return Ok(vec![]);
    };
    let Rules: Vec<PermissionRule> = crate::Wire::Decode(Rules)?;
    Ok(Rules.iter().map(|Rule| Label(Rule, Locale)).collect())
}
pub fn List(Value: &Value) -> Result<PermissionRuleList> {
    ArmillaryProtocol::ValidateDocument("PermissionRuleList", Value)
        .map_err(|Reason| Failure::New("Protocol.Invalid", Reason))?;
    crate::Wire::Decode(Value)
}

#[cfg(test)]
mod Tests {
    use super::*;

    #[test]
    fn RulesReadAsWhatTheyCover() {
        let Locale = Locale::New("zh-Hans");
        for (Value, Text) in [
            (
                serde_json::json!({"Tool":"Exec","Program":"cargo","Arguments":["test"],"More":true}),
                "cargo test …",
            ),
            (
                serde_json::json!({"Tool":"Exec","Program":"rm","Arguments":["-r","a b"]}),
                "rm -r 'a b'",
            ),
            (
                serde_json::json!({"Tool":"Edit","Path":"src/**"}),
                "Edit src/**",
            ),
        ] {
            assert_eq!(
                Label(&serde_json::from_value(Value).unwrap(), &Locale),
                Text
            );
        }
    }
}
