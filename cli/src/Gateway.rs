//! Gateway presentation/transport only. Native requests and credentials stay with the Host.
use crate::{
    Locale,
    Messages::Message as M,
    Ports::{ClientPort, Command, GatewayCommand},
    Registry::{ConfigurationKind, GatewayConfigurationKindNames, GatewayOperation, KindNames},
    Transport::{Failure, Result},
};
use ArmillaryProtocol::LimitRequestBytes;
use clap::{ArgMatches, Command as Cli};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{IsTerminal, Read, Write},
};
mod Presentation;

/// The configuration kinds the gateway catalog holds.
const CatalogKinds: &[ConfigurationKind] = &[
    ConfigurationKind::Instances,
    ConfigurationKind::Bindings,
    ConfigurationKind::Recipes,
    ConfigurationKind::Capabilities,
    ConfigurationKind::CapabilityBindings,
];
const CatalogKindNames: [&str; CatalogKinds.len()] = KindNames(CatalogKinds);
/// The gateway's own configuration kinds.
const PolicyKinds: [&str; GatewayConfigurationKindNames.len()] = GatewayConfigurationKindNames;
const fn EveryKind<const Count: usize>() -> [&'static str; Count] {
    let mut Names = [""; Count];
    let mut Index = 0;
    while Index < Count {
        Names[Index] = if Index < CatalogKindNames.len() {
            CatalogKindNames[Index]
        } else {
            PolicyKinds[Index - CatalogKindNames.len()]
        };
        Index += 1;
    }
    Names
}
/// Every kind a gateway command accepts.
pub const Kinds: [&str; CatalogKinds.len() + PolicyKinds.len()] = EveryKind();
pub fn Cli(Locale: &Locale) -> Cli {
    crate::App::Arguments::Noun(Locale, "Gateway")
}
/// Where the gateway keeps a kind: its catalog, or its own configurations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Namespace {
    Catalog,
    Configurations,
}
impl Namespace {
    fn Publishes(self) -> GatewayOperation {
        match self {
            Self::Catalog => GatewayOperation::CatalogPublish,
            Self::Configurations => GatewayOperation::ConfigurationsPublish,
        }
    }
    fn Lists(self) -> GatewayOperation {
        match self {
            Self::Catalog => GatewayOperation::CatalogList,
            Self::Configurations => GatewayOperation::ConfigurationsList,
        }
    }
    fn Reads(self) -> GatewayOperation {
        match self {
            Self::Catalog => GatewayOperation::CatalogRead,
            Self::Configurations => GatewayOperation::ConfigurationsRead,
        }
    }
}
pub fn Namespace(Kind: &str) -> Result<Namespace> {
    if CatalogKindNames.contains(&Kind) {
        Ok(Namespace::Catalog)
    } else if PolicyKinds.contains(&Kind) {
        Ok(Namespace::Configurations)
    } else {
        Err(Failure::New(
            "Gateway.Kind",
            "Unknown gateway configuration kind",
        ))
    }
}
pub async fn Call(Port: &ClientPort, Operation: GatewayOperation, Input: Value) -> Result<Value> {
    Port.Request(Command::Gateway(GatewayCommand { Operation, Input }))
        .await
}
fn Text<'a>(Arguments: &'a ArgMatches, Key: &str) -> Result<&'a str> {
    Arguments
        .get_one::<String>(Key)
        .map(String::as_str)
        .ok_or_else(|| Failure::New("Argument.Missing", "Missing gateway argument"))
}
fn Number(Arguments: &ArgMatches, Key: &str) -> Result<u64> {
    Text(Arguments, Key)?
        .parse()
        .map_err(|_| Failure::New("Argument.Number", "Invalid decimal number"))
}
pub fn ReadConfiguration(Path: &str) -> Result<Value> {
    let File = std::fs::File::open(Path)
        .map_err(|_| Failure::New("File.Read", "Cannot read configuration file"))?;
    let mut Bytes = Vec::new();
    File.take(LimitRequestBytes + 1)
        .read_to_end(&mut Bytes)
        .map_err(|_| Failure::New("File.Read", "Cannot read configuration file"))?;
    if Bytes.len() as u64 > LimitRequestBytes {
        return Err(Failure::New(
            "Request.TooLarge",
            "Configuration exceeds 1 MiB",
        ));
    }
    serde_json::from_slice(&Bytes).map_err(|_| {
        Failure::New(
            "Request.Invalid",
            "Configuration file must contain valid JSON",
        )
    })
}
pub fn Publication(
    Kind: &str,
    Body: Value,
    Expected: u64,
    Operation: &str,
) -> Result<GatewayCommand> {
    let Namespace = Namespace(Kind)?;
    let mut Input = json!({"ExpectedRevision":Expected,"Configuration":{"Kind":Kind,"Value":Body}});
    if Namespace == Namespace::Configurations {
        Input["OperationId"] = json!(Operation);
    }
    Ok(GatewayCommand {
        Operation: Namespace.Publishes(),
        Input,
    })
}
pub fn List(Kind: &str, Limit: u64, After: Option<&str>) -> Result<GatewayCommand> {
    let Namespace = Namespace(Kind)?;
    let mut Input = json!({"Kind":Kind,"Limit":Limit});
    if let Some(After) = After {
        Input["AfterId"] = json!(After);
    }
    Ok(GatewayCommand {
        Operation: Namespace.Lists(),
        Input,
    })
}
pub fn Get(Kind: &str, Id: &str, Revision: u64) -> Result<GatewayCommand> {
    Ok(GatewayCommand {
        Operation: Namespace(Kind)?.Reads(),
        Input: json!({"Kind":Kind,"Reference":{"Id":Id,"Revision":Revision}}),
    })
}
/// Runs a `credential` command: the status of a secret reference, or a
/// write of a managed credential whose value never appears as an argument.
pub async fn ExecuteCredential(
    Port: &ClientPort,
    Noun: &ArgMatches,
    Locale: &Locale,
) -> Result<Value> {
    let (Verb, Arguments) = Noun
        .subcommand()
        .ok_or_else(|| Failure::New("Argument.Command", "Missing credential command"))?;
    let Reference = Text(Arguments, "Reference")?;
    if Verb == "Get" {
        return Call(
            Port,
            GatewayOperation::CredentialsStatus,
            json!({"SecretRef":Reference}),
        )
        .await;
    }
    let Secret = ReadSecret(
        Arguments.get_one::<String>("File").map(String::as_str),
        Arguments.get_flag("Stdin"),
        Locale,
    )?;
    Call(
        Port,
        GatewayOperation::CredentialsWrite,
        json!({"SecretRef":Reference,"OperationId":Text(Arguments,"Operation")?,"ExpectedRevision":Number(Arguments,"Expected")?,"Value":Secret}),
    )
    .await
}
pub async fn Execute(Port: &ClientPort, Noun: &ArgMatches) -> Result<Value> {
    let (Verb, Arguments) = Noun
        .subcommand()
        .ok_or_else(|| Failure::New("Argument.Command", "Missing gateway command"))?;
    let Operation = match Verb {
        "Roster" => GatewayOperation::RostersList,
        "Status" => GatewayOperation::InstancesStatus,
        "Probe" => GatewayOperation::InstancesProbe,
        "Health" => GatewayOperation::HealthRead,
        "Usage" => return Send(Port, Usage(Arguments)?).await,
        _ => return Err(Failure::New("Argument.Command", "Unknown gateway command")),
    };
    let mut Input = json!({"Instance":{"Id":Text(Arguments,"Id")?}});
    if Arguments.get_one::<String>("Revision").is_some() {
        Input["Instance"]["Revision"] = json!(Number(Arguments, "Revision")?);
    }
    if Operation == GatewayOperation::RostersList {
        Input["Limit"] = json!(Number(Arguments, "Limit")?);
        if let Some(After) = Arguments.get_one::<String>("After") {
            Input["AfterId"] = json!(After);
        }
    }
    Send(Port, GatewayCommand { Operation, Input }).await
}
/// `Name · Driver` of each instance by ID, as the last gateway command found them.
async fn InferenceServices(Port: &ClientPort) -> Result<Vec<Value>> {
    let Data = Port
        .Request(Command::Host(crate::Ports::HostCommand::Services))
        .await?;
    ArmillaryProtocol::ValidateDocument("ServiceDirectory", &Data)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error))?;
    let Directory: ArmillaryProtocol::ServiceDirectory = serde_json::from_value(Data)
        .map_err(|Error| Failure::New("Protocol.Invalid", Error.to_string()))?;
    Ok(Directory
        .LanguageModels
        .Items
        .into_iter()
        .chain(Directory.SpecializedInference.Items)
        .map(|Item| json!(Item))
        .collect())
}

static InstanceLabels: std::sync::Mutex<BTreeMap<String, String>> =
    std::sync::Mutex::new(BTreeMap::new());
/// How a view shows an instance reference: its name and driver, then its ID and revision.
pub(crate) fn InstanceLabel(Reference: &Value) -> Option<String> {
    let Id = Reference["Id"].as_str()?;
    let Label = InstanceLabels.lock().ok()?.get(Id)?.clone();
    Some(match Reference["Revision"].as_u64() {
        Some(Revision) => format!("{Label} ({Id}@{Revision})"),
        None => format!("{Label} ({Id})"),
    })
}
/// Sends a gateway command. An instance it names by ID, `Driver/Name` or name is
/// resolved first, at its newest revision unless one is given; the instances'
/// names are kept for the views of the result.
pub async fn Send(Port: &ClientPort, mut Command: GatewayCommand) -> Result<Value> {
    use crate::App::Configuration::{DriverName, InstanceName, NamedInstance};
    let Named =
        Command.Input["Instance"]["Id"].is_string() || Command.Input["InstanceId"].is_string();
    let Shows = Named
        || matches!(
            Command.Operation,
            GatewayOperation::UsageQuery | GatewayOperation::HealthRead
        );
    if Shows {
        let Listed = InferenceServices(Port).await;
        let Instances = match Listed {
            Ok(Instances) => Instances,
            Err(Error) if Named => return Err(Error),
            Err(_) => Vec::new(),
        };
        if let Ok(mut Labels) = InstanceLabels.lock() {
            *Labels = Instances
                .iter()
                .filter_map(|Instance| {
                    Some((
                        Instance["Id"].as_str()?.to_owned(),
                        format!(
                            "{} · {}",
                            InstanceName(Instance),
                            DriverName(crate::Present::OptionalText(&Instance["Driver"]))
                        ),
                    ))
                })
                .collect();
        }
        if let Some(Argument) = Command.Input["Instance"]["Id"].as_str() {
            let Instance = NamedInstance(&Instances, Argument)?;
            if Command.Input["Instance"].get("Revision").is_none() {
                Command.Input["Instance"]["Revision"] = Instance["Revision"].clone();
            }
            Command.Input["Instance"]["Id"] = Instance["Id"].clone();
        }
        if let Some(Argument) = Command.Input["InstanceId"].as_str() {
            Command.Input["InstanceId"] = NamedInstance(&Instances, Argument)?["Id"].clone();
        }
    }
    Port.Request(Command::Gateway(Command)).await
}
pub fn Usage(Arguments: &ArgMatches) -> Result<GatewayCommand> {
    let mut Input = json!({"FromUnixMs":Number(Arguments,"From")?,"UntilUnixMs":Number(Arguments,"Until")?,"Limit":Number(Arguments,"Limit")?});
    for (Arg, Key) in [
        ("Instance", "InstanceId"),
        ("Consumer", "Consumer"),
        ("Call", "CallId"),
        ("State", "State"),
    ] {
        if let Some(Filter) = Arguments.get_one::<String>(Arg) {
            Input[Key] = json!(Filter);
        }
    }
    if Arguments.get_one::<String>("After").is_some() {
        Input["AfterSequence"] = json!(Number(Arguments, "After")?);
    }
    Ok(GatewayCommand {
        Operation: GatewayOperation::UsageQuery,
        Input,
    })
}
pub fn ReadSecret(Path: Option<&str>, Stdin: bool, Locale: &Locale) -> Result<String> {
    let mut Bytes = Vec::new();
    if let Some(Path) = Path {
        let File = std::fs::File::open(Path)
            .map_err(|_| Failure::New("Secret.Input", "Cannot read credential input"))?;
        let Meta = File
            .metadata()
            .map_err(|_| Failure::New("Secret.Input", "Cannot inspect credential input"))?;
        if !Meta.is_file() || Meta.len() > 16386 {
            return Err(Failure::New(
                "Secret.Input",
                "Credential input must be a bounded private file",
            ));
        }
        if ArmillaryClientCore::Platform::SharedPermissions(&Meta) {
            return Err(Failure::New(
                "Secret.Input",
                "Credential input must not be accessible by group or others",
            ));
        }
        File.take(16387)
            .read_to_end(&mut Bytes)
            .map_err(|_| Failure::New("Secret.Input", "Cannot read credential input"))?;
    } else if Stdin && !std::io::stdin().is_terminal() {
        std::io::stdin()
            .take(16387)
            .read_to_end(&mut Bytes)
            .map_err(|_| Failure::New("Secret.Input", "Cannot read credential input"))?;
    } else if !Stdin && std::io::stdin().is_terminal() && std::io::stderr().is_terminal() {
        use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
        struct Raw;
        impl Drop for Raw {
            fn drop(&mut self) {
                // Best effort while leaving hidden input: a terminal that
                // cannot leave raw mode has no other way to be restored here.
                if crossterm::terminal::disable_raw_mode().is_err() {
                    crate::Output::Notice("Terminal restoration failed");
                }
                crate::Output::Notice("");
            }
        }
        crate::Output::Prompt(format_args!("{}: ", Locale.T(M::GatewaySecretPrompt)));
        // A prompt that cannot be flushed only appears late; the input is still read.
        if std::io::stderr().flush().is_err() {
            crate::Output::Notice("Terminal restoration failed");
        }
        crossterm::terminal::enable_raw_mode()
            .map_err(|_| Failure::New("Secret.Input", "Hidden input unavailable"))?;
        let _Raw = Raw;
        let mut Value = String::new();
        loop {
            if let Event::Key(Key) = crossterm::event::read()
                .map_err(|_| Failure::New("Secret.Input", "Hidden input failed"))?
            {
                if Key.kind == KeyEventKind::Release {
                    continue;
                }
                match Key.code {
                    KeyCode::Enter => break,
                    KeyCode::Esc => {
                        return Err(Failure::New(
                            "Secret.Cancelled",
                            "Credential input cancelled",
                        ));
                    }
                    KeyCode::Char('c') if Key.modifiers.contains(KeyModifiers::CONTROL) => {
                        return Err(Failure::New(
                            "Secret.Cancelled",
                            "Credential input cancelled",
                        ));
                    }
                    KeyCode::Backspace => {
                        Value.pop();
                    }
                    KeyCode::Char(Character)
                        if !Character.is_control()
                            && !Key.modifiers.contains(KeyModifiers::CONTROL)
                            && Value.len() + Character.len_utf8() <= 16384 =>
                    {
                        Value.push(Character)
                    }
                    _ => {}
                }
            }
        }
        return Ok(Value);
    } else {
        return Err(Failure::New(
            "Secret.Input",
            "Use a private file, redirected --stdin or an interactive terminal",
        ));
    }
    let Value = String::from_utf8(Bytes)
        .map_err(|_| Failure::New("Secret.Input", "Credential input is not UTF-8"))?;
    let Value = Value.trim_end_matches(['\r', '\n']);
    if Value.is_empty() || Value.len() > 16384 || Value.chars().any(char::is_control) {
        return Err(Failure::New("Secret.Input", "Invalid credential input"));
    }
    Ok(Value.into())
}
pub fn Document(
    Value: &Value,
    Locale: &Locale,
    Limit: Option<usize>,
) -> Result<crate::Present::Text> {
    // An instance reads as its name and driver, followed by its ID.
    let Labelled;
    let Value = match InstanceLabel(&Value["Instance"]) {
        Some(Label) if Value.is_object() => {
            let mut Copy = Value.clone();
            Copy["Instance"] = Value::String(Label);
            Labelled = Copy;
            &Labelled
        }
        _ => Value,
    };
    crate::Views::Resources::Gateway(Value, Locale, Limit, Presentation::Document(Value, Locale))
}
pub fn Format(Value: &Value, Locale: &Locale) -> Result<String> {
    Ok(Document(Value, Locale, None)?.Unstyled())
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn UsageFiltersAreSharedWithTheTerminal() {
        let Matches = Cli(&Locale::New("en"))
            .try_get_matches_from([
                "Gateway",
                "Usage",
                "--From",
                "10",
                "--Until",
                "20",
                "--After",
                "2",
                "--Limit",
                "3",
                "--Instance",
                "A",
                "--Consumer",
                "Deferent.Generate",
                "--State",
                "Uncertain",
                "--Call",
                "C",
            ])
            .unwrap();
        let Command = Usage(Matches.subcommand_matches("Usage").unwrap()).unwrap();
        assert_eq!(
            Command.Input,
            json!({"FromUnixMs":10,"UntilUnixMs":20,"AfterSequence":2,"Limit":3,"InstanceId":"A","Consumer":"Deferent.Generate","State":"Uncertain","CallId":"C"})
        );
    }
    #[test]
    fn NativePublicationPreservesExtensionsAndSecretCommandHasNoValueArgument() {
        let Body =
            json!({"Id":"native","Revision":2,"Parameters":{"provider_only":{"mode":"ē 星"}}});
        let Command = Publication("Bindings", Body.clone(), 1, "Stable").unwrap();
        assert_eq!(Command.Operation, GatewayOperation::CatalogPublish);
        let Policy = Publication("InstancePolicies", json!({}), 1, "Stable").unwrap();
        assert_eq!(Policy.Operation, GatewayOperation::ConfigurationsPublish);
        assert_eq!(Policy.Input["Configuration"]["Kind"], "InstancePolicies");
        assert_eq!(Policy.Input["OperationId"], "Stable");
        assert_eq!(Command.Input["Configuration"]["Value"], Body);
        for Language in ["en", "zh-Hans", "la"] {
            let Locale = Locale::New(Language);
            assert!(
                crate::App::Arguments::Noun(&Locale, "Credential")
                    .try_get_matches_from([
                        "Credential",
                        "Set",
                        "managed:a",
                        "--Expected",
                        "0",
                        "--Operation",
                        "Op",
                        "--Value",
                        "Secret"
                    ])
                    .is_err()
            );
            assert!(
                crate::App::Arguments::Noun(&Locale, "Credential")
                    .try_get_matches_from([
                        "Credential",
                        "Set",
                        "managed:a",
                        "--Expected",
                        "0",
                        "--Operation",
                        "Op",
                        "--Stdin"
                    ])
                    .is_ok()
            );
        }
    }
    #[test]
    fn CredentialInputReadsOnlyBoundedPrivateFiles() {
        let Temp = tempfile::NamedTempFile::new().unwrap();
        let Path = Temp.path().to_str().unwrap();
        std::fs::write(Path, "private-fixture\n").unwrap();
        assert_eq!(
            ReadSecret(Some(Path), false, &Locale::New("en")).unwrap(),
            "private-fixture"
        );
        std::fs::write(Path, "X".repeat(16385)).unwrap();
        assert!(ReadSecret(Some(Path), false, &Locale::New("en")).is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::write(Path, "private-fixture").unwrap();
            std::fs::set_permissions(Path, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(ReadSecret(Some(Path), false, &Locale::New("en")).is_err());
        }
    }
}
