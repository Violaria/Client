//! Gateway presentation/transport only. Native requests and credentials stay with the Host.
use crate::{
    Locale,
    messages::Message as M,
    ports::{ClientPort, Command, GatewayCommand},
    registry::{ConfigurationKind, GATEWAY_CONFIGURATION_KIND_NAMES, GatewayOperation, kindNames},
    transport::{Failure, Result},
};
use armillaryProtocol::LIMIT_REQUEST_BYTES;
use clap::{ArgMatches, Command as Cli};
use serde_json::{Value, json};
use std::io::{IsTerminal, Read, Write};
mod presentation;

/// The configuration kinds the gateway catalog holds.
const CATALOG_KINDS: &[ConfigurationKind] = &[
    ConfigurationKind::Instances,
    ConfigurationKind::Bindings,
    ConfigurationKind::Recipes,
    ConfigurationKind::Capabilities,
    ConfigurationKind::CapabilityBindings,
];
const CATALOG_KIND_NAMES: [&str; CATALOG_KINDS.len()] = kindNames(CATALOG_KINDS);
/// The gateway's own configuration kinds.
const POLICY_KINDS: [&str; GATEWAY_CONFIGURATION_KIND_NAMES.len()] =
    GATEWAY_CONFIGURATION_KIND_NAMES;
const fn everyKind<const COUNT: usize>() -> [&'static str; COUNT] {
    let mut names = [""; COUNT];
    let mut index = 0;
    while index < COUNT {
        names[index] = if index < CATALOG_KIND_NAMES.len() {
            CATALOG_KIND_NAMES[index]
        } else {
            POLICY_KINDS[index - CATALOG_KIND_NAMES.len()]
        };
        index += 1;
    }
    names
}
/// Every kind a gateway command accepts.
pub const KINDS: [&str; CATALOG_KINDS.len() + POLICY_KINDS.len()] = everyKind();
pub fn cli(locale: &Locale) -> Cli {
    crate::app::arguments::noun(locale, "gateway")
}
/// Where the gateway keeps a kind: its catalog, or its own configurations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Namespace {
    Catalog,
    Configurations,
}
impl Namespace {
    fn publishes(self) -> GatewayOperation {
        match self {
            Self::Catalog => GatewayOperation::CatalogPublish,
            Self::Configurations => GatewayOperation::ConfigurationsPublish,
        }
    }
    fn lists(self) -> GatewayOperation {
        match self {
            Self::Catalog => GatewayOperation::CatalogList,
            Self::Configurations => GatewayOperation::ConfigurationsList,
        }
    }
    fn reads(self) -> GatewayOperation {
        match self {
            Self::Catalog => GatewayOperation::CatalogRead,
            Self::Configurations => GatewayOperation::ConfigurationsRead,
        }
    }
}
pub fn namespace(kind: &str) -> Result<Namespace> {
    if CATALOG_KIND_NAMES.contains(&kind) {
        Ok(Namespace::Catalog)
    } else if POLICY_KINDS.contains(&kind) {
        Ok(Namespace::Configurations)
    } else {
        Err(Failure::new(
            "gateway.kind",
            "Unknown gateway configuration kind",
        ))
    }
}
pub async fn call(port: &ClientPort, operation: GatewayOperation, input: Value) -> Result<Value> {
    port.request(Command::Gateway(GatewayCommand { operation, input }))
        .await
}
fn text<'a>(arguments: &'a ArgMatches, key: &str) -> Result<&'a str> {
    arguments
        .get_one::<String>(key)
        .map(String::as_str)
        .ok_or_else(|| Failure::new("argument.missing", "Missing gateway argument"))
}
fn number(arguments: &ArgMatches, key: &str) -> Result<u64> {
    text(arguments, key)?
        .parse()
        .map_err(|_| Failure::new("argument.number", "Invalid decimal number"))
}
pub fn readConfiguration(path: &str) -> Result<Value> {
    let file = std::fs::File::open(path)
        .map_err(|_| Failure::new("file.read", "Cannot read configuration file"))?;
    let mut bytes = Vec::new();
    file.take(LIMIT_REQUEST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Failure::new("file.read", "Cannot read configuration file"))?;
    if bytes.len() as u64 > LIMIT_REQUEST_BYTES {
        return Err(Failure::new(
            "request.tooLarge",
            "Configuration exceeds 1 MiB",
        ));
    }
    serde_json::from_slice(&bytes).map_err(|_| {
        Failure::new(
            "request.invalid",
            "Configuration file must contain valid JSON",
        )
    })
}
pub fn publication(
    kind: &str,
    body: Value,
    expected: u64,
    operation: &str,
) -> Result<GatewayCommand> {
    let namespace = namespace(kind)?;
    let mut input = json!({"expectedRevision":expected,"configuration":{"kind":kind,"value":body}});
    if namespace == Namespace::Configurations {
        input["operationId"] = json!(operation);
    }
    Ok(GatewayCommand {
        operation: namespace.publishes(),
        input,
    })
}
pub fn list(kind: &str, limit: u64, after: Option<&str>) -> Result<GatewayCommand> {
    let namespace = namespace(kind)?;
    let mut input = json!({"kind":kind,"limit":limit});
    if let Some(after) = after {
        input["afterId"] = json!(after);
    }
    Ok(GatewayCommand {
        operation: namespace.lists(),
        input,
    })
}
pub fn get(kind: &str, id: &str, revision: u64) -> Result<GatewayCommand> {
    Ok(GatewayCommand {
        operation: namespace(kind)?.reads(),
        input: json!({"kind":kind,"reference":{"id":id,"revision":revision}}),
    })
}
/// Runs a `credential` command: the status of a secret reference, or a
/// write of a managed credential whose value never appears as an argument.
pub async fn executeCredential(
    port: &ClientPort,
    noun: &ArgMatches,
    locale: &Locale,
) -> Result<Value> {
    let (verb, arguments) = noun
        .subcommand()
        .ok_or_else(|| Failure::new("argument.command", "Missing credential command"))?;
    let reference = text(arguments, "reference")?;
    if verb == "get" {
        return call(
            port,
            GatewayOperation::CredentialsStatus,
            json!({"secretRef":reference}),
        )
        .await;
    }
    let secret = readSecret(
        arguments.get_one::<String>("file").map(String::as_str),
        arguments.get_flag("stdin"),
        locale,
    )?;
    call(
        port,
        GatewayOperation::CredentialsWrite,
        json!({"secretRef":reference,"operationId":text(arguments,"operation")?,"expectedRevision":number(arguments,"expected")?,"value":secret}),
    )
    .await
}
pub async fn execute(port: &ClientPort, noun: &ArgMatches) -> Result<Value> {
    let (command, arguments) = noun
        .subcommand()
        .ok_or_else(|| Failure::new("argument.command", "Missing gateway command"))?;
    match command {
        "roster" => {
            let mut input = json!({"instance":{"id":text(arguments,"id")?,"revision":number(arguments,"revision")?},"limit":number(arguments,"limit")?});
            if let Some(after) = arguments.get_one::<String>("after") {
                input["afterId"] = json!(after);
            }
            call(port, GatewayOperation::RostersList, input).await
        }
        "status" | "probe" | "health" => {
            call(
                port,
                match command {
                    "status" => GatewayOperation::InstancesStatus,
                    "probe" => GatewayOperation::InstancesProbe,
                    _ => GatewayOperation::HealthRead,
                },
                json!({"instance":{"id":text(arguments,"id")?,"revision":number(arguments,"revision")?}}),
            )
            .await
        }
        "usage" => port.request(Command::Gateway(usage(arguments)?)).await,
        _ => Err(Failure::new("argument.command", "Unknown gateway command")),
    }
}
pub fn usage(arguments: &ArgMatches) -> Result<GatewayCommand> {
    let mut input = json!({"fromUnixMs":number(arguments,"from")?,"untilUnixMs":number(arguments,"until")?,"limit":number(arguments,"limit")?});
    for (arg, key) in [
        ("instance", "instanceId"),
        ("consumer", "consumer"),
        ("call", "callId"),
        ("state", "state"),
    ] {
        if let Some(filter) = arguments.get_one::<String>(arg) {
            input[key] = json!(filter);
        }
    }
    if arguments.get_one::<String>("after").is_some() {
        input["afterSequence"] = json!(number(arguments, "after")?);
    }
    Ok(GatewayCommand {
        operation: GatewayOperation::UsageQuery,
        input,
    })
}
pub fn readSecret(path: Option<&str>, stdin: bool, locale: &Locale) -> Result<String> {
    let mut bytes = Vec::new();
    if let Some(path) = path {
        let file = std::fs::File::open(path)
            .map_err(|_| Failure::new("secret.input", "Cannot read credential input"))?;
        let meta = file
            .metadata()
            .map_err(|_| Failure::new("secret.input", "Cannot inspect credential input"))?;
        if !meta.is_file() || meta.len() > 16386 {
            return Err(Failure::new(
                "secret.input",
                "Credential input must be a bounded private file",
            ));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if meta.permissions().mode() & 0o077 != 0 {
                return Err(Failure::new(
                    "secret.input",
                    "Credential input must not be accessible by group or others",
                ));
            }
        }
        file.take(16387)
            .read_to_end(&mut bytes)
            .map_err(|_| Failure::new("secret.input", "Cannot read credential input"))?;
    } else if stdin && !std::io::stdin().is_terminal() {
        std::io::stdin()
            .take(16387)
            .read_to_end(&mut bytes)
            .map_err(|_| Failure::new("secret.input", "Cannot read credential input"))?;
    } else if !stdin && std::io::stdin().is_terminal() && std::io::stderr().is_terminal() {
        use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
        struct Raw;
        impl Drop for Raw {
            fn drop(&mut self) {
                // Best effort while leaving hidden input: a terminal that
                // cannot leave raw mode has no other way to be restored here.
                let _ = crossterm::terminal::disable_raw_mode();
                crate::output::notice("");
            }
        }
        crate::output::prompt(format_args!("{}: ", locale.t(M::GatewaySecretPrompt)));
        // A prompt that cannot be flushed only appears late; the input is still read.
        let _ = std::io::stderr().flush();
        crossterm::terminal::enable_raw_mode()
            .map_err(|_| Failure::new("secret.input", "Hidden input unavailable"))?;
        let _raw = Raw;
        let mut value = String::new();
        loop {
            if let Event::Key(key) = crossterm::event::read()
                .map_err(|_| Failure::new("secret.input", "Hidden input failed"))?
            {
                if key.kind == KeyEventKind::Release {
                    continue;
                }
                match key.code {
                    KeyCode::Enter => break,
                    KeyCode::Esc => {
                        return Err(Failure::new(
                            "secret.cancelled",
                            "Credential input cancelled",
                        ));
                    }
                    KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        return Err(Failure::new(
                            "secret.cancelled",
                            "Credential input cancelled",
                        ));
                    }
                    KeyCode::Backspace => {
                        value.pop();
                    }
                    KeyCode::Char(character)
                        if !character.is_control()
                            && !key.modifiers.contains(KeyModifiers::CONTROL)
                            && value.len() + character.len_utf8() <= 16384 =>
                    {
                        value.push(character)
                    }
                    _ => {}
                }
            }
        }
        return Ok(value);
    } else {
        return Err(Failure::new(
            "secret.input",
            "Use a private file, redirected --stdin or an interactive terminal",
        ));
    }
    let value = String::from_utf8(bytes)
        .map_err(|_| Failure::new("secret.input", "Credential input is not UTF-8"))?;
    let value = value.trim_end_matches(['\r', '\n']);
    if value.is_empty() || value.len() > 16384 || value.chars().any(char::is_control) {
        return Err(Failure::new("secret.input", "Invalid credential input"));
    }
    Ok(value.into())
}
pub fn document(
    value: &Value,
    locale: &Locale,
    limit: Option<usize>,
) -> Result<crate::present::Text> {
    crate::views::resources::gateway(value, locale, limit, presentation::document(value, locale))
}
pub fn format(value: &Value, locale: &Locale) -> Result<String> {
    Ok(document(value, locale, None)?.unstyled())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn usageFiltersAreSharedWithTheTerminal() {
        let matches = cli(&Locale::new("en"))
            .try_get_matches_from([
                "gateway",
                "usage",
                "--from",
                "10",
                "--until",
                "20",
                "--after",
                "2",
                "--limit",
                "3",
                "--instance",
                "a",
                "--consumer",
                "deferent.generate",
                "--state",
                "uncertain",
                "--call",
                "c",
            ])
            .unwrap();
        let command = usage(matches.subcommand_matches("usage").unwrap()).unwrap();
        assert_eq!(
            command.input,
            json!({"fromUnixMs":10,"untilUnixMs":20,"afterSequence":2,"limit":3,"instanceId":"a","consumer":"deferent.generate","state":"uncertain","callId":"c"})
        );
    }
    #[test]
    fn nativePublicationPreservesExtensionsAndSecretCommandHasNoValueArgument() {
        let body =
            json!({"id":"native","revision":2,"parameters":{"provider_only":{"mode":"ē 星"}}});
        let command = publication("bindings", body.clone(), 1, "stable").unwrap();
        assert_eq!(command.operation, GatewayOperation::CatalogPublish);
        let policy = publication("instancePolicies", json!({}), 1, "stable").unwrap();
        assert_eq!(policy.operation, GatewayOperation::ConfigurationsPublish);
        assert_eq!(policy.input["configuration"]["kind"], "instancePolicies");
        assert_eq!(policy.input["operationId"], "stable");
        assert_eq!(command.input["configuration"]["value"], body);
        for language in ["en", "zh-Hans", "la"] {
            let locale = Locale::new(language);
            assert!(
                crate::app::arguments::noun(&locale, "credential")
                    .try_get_matches_from([
                        "credential",
                        "set",
                        "managed:a",
                        "--expected",
                        "0",
                        "--operation",
                        "op",
                        "--value",
                        "secret"
                    ])
                    .is_err()
            );
            assert!(
                crate::app::arguments::noun(&locale, "credential")
                    .try_get_matches_from([
                        "credential",
                        "set",
                        "managed:a",
                        "--expected",
                        "0",
                        "--operation",
                        "op",
                        "--stdin"
                    ])
                    .is_ok()
            );
        }
    }
    #[test]
    fn credentialInputReadsOnlyBoundedPrivateFiles() {
        let temp = tempfile::NamedTempFile::new().unwrap();
        let path = temp.path().to_str().unwrap();
        std::fs::write(path, "private-fixture\n").unwrap();
        assert_eq!(
            readSecret(Some(path), false, &Locale::new("en")).unwrap(),
            "private-fixture"
        );
        std::fs::write(path, "x".repeat(16385)).unwrap();
        assert!(readSecret(Some(path), false, &Locale::new("en")).is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::write(path, "private-fixture").unwrap();
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(readSecret(Some(path), false, &Locale::new("en")).is_err());
        }
    }
}
