//! Builds the argument parser and help output from the command table.
use super::Commands::{Accepts, CommandSpec, Commands, Form, NounTable, Parameter};
use crate::{
    Locale,
    Messages::Message as M,
    Transport::{Failure, Result},
};
use clap::{Arg, ArgAction, ArgMatches, Command};

fn Argument(Locale: &Locale, Name: &'static str, Label: M<'_>) -> Arg {
    Arg::new(Name).help(Locale.T(Label))
}
fn Node(Locale: &Locale, Name: &'static str, Label: M<'_>) -> Command {
    Command::new(Name)
        .about(Locale.T(Label))
        .disable_help_flag(true)
        .disable_help_subcommand(true)
        .help_template(format!(
            "Armillary CLI\n{{about}}\n\n{}: {{usage}}\n\n{{all-args}}{{after-help}}",
            Locale.T(M::Usage)
        ))
        .subcommand_help_heading(Locale.T(M::Commands))
        .next_help_heading(Locale.T(M::Options))
        .arg(
            Argument(Locale, "Help", M::Help)
                .long("Help")
                .short('h')
                .action(ArgAction::Help),
        )
}
fn Decimal(Least: u64) -> clap::builder::ValueParser {
    clap::builder::ValueParser::new(move |Text: &str| {
        Text.parse::<u64>()
            .ok()
            .filter(|Number| *Number >= Least)
            .map(|_| Text.to_string())
            .ok_or("Invalid decimal number")
    })
}
fn Degrees(Limit: f64) -> clap::builder::ValueParser {
    clap::builder::ValueParser::new(move |Text: &str| {
        Text.parse::<f64>()
            .ok()
            .filter(|Degrees| Degrees.abs() <= Limit)
            .map(|_| Text.to_string())
            .ok_or("Invalid number of degrees")
    })
}
/// One of the declared values, however its capitals and hyphens are written.
fn Choice(
    Values: &'static [&'static str],
    Shown: fn(&str) -> String,
) -> clap::builder::ValueParser {
    clap::builder::ValueParser::new(move |Text: &str| {
        Values
            .iter()
            .find(|Value| super::Spelling::Same(Value, Text))
            .map(|Value| (*Value).to_owned())
            .ok_or_else(|| {
                let Shown: Vec<_> = Values.iter().map(|Value| Shown(Value)).collect();
                format!("expected one of: {}", Shown.join(", "))
            })
    })
}
fn ParameterArgument(Locale: &Locale, Parameter: &Parameter) -> Arg {
    let mut Argument = Argument(Locale, Parameter.Name, (Parameter.Label)());
    Argument = match Parameter.Form {
        Form::Positional => Argument,
        Form::Option => Argument.long(Parameter.Name),
        Form::Flag => Argument.long(Parameter.Name).action(ArgAction::SetTrue),
        // `--set name=value` reads as the Session settings command does.
        Form::Repeated if Parameter.Name == "Control" => Argument
            .long(Parameter.Name)
            .visible_alias("Set")
            .action(ArgAction::Append),
        Form::Repeated => Argument.long(Parameter.Name).action(ArgAction::Append),
    };
    Argument = match Parameter.Accepts {
        Accepts::Text => Argument,
        Accepts::Number(Least) => Argument.value_parser(Decimal(Least)),
        Accepts::Choice(Values) => Argument.value_parser(Choice(Values, super::Spelling::Shown)),
        Accepts::Name(Values) => Argument.value_parser(Choice(Values, str::to_owned)),
        // A southern latitude or a western longitude begins with a minus sign.
        Accepts::Degrees(Limit) => Argument
            .value_parser(Degrees(Limit))
            .allow_negative_numbers(true),
        Accepts::MemoryOperation => Argument.value_parser(
            ArmillaryProtocol::MemoryOperations
                .iter()
                .map(|Operation| Operation.0)
                .collect::<Vec<_>>(),
        ),
    };
    if let Some(Value) = Parameter.Default {
        Argument = Argument.default_value(Value);
    }
    if let Some(Other) = Parameter.Unless {
        Argument = Argument.required_unless_present(Other);
    }
    if !Parameter.Needs.is_empty() {
        Argument = Argument.requires(Needed(Parameter));
    }
    Argument
        .required(Parameter.Required)
        .conflicts_with_all(Parameter.Conflicts)
        .requires_ifs(Parameter.Requires.iter().map(|Other| {
            (
                clap::builder::ArgPredicate::IsPresent,
                clap::Id::from(*Other),
            )
        }))
}
/// The group of the parameters one of which `parameter` needs.
fn Needed(Parameter: &Parameter) -> String {
    format!("{}Needs", Parameter.Name)
}
fn Verb(Locale: &Locale, Command: &CommandSpec) -> Command {
    Command.Parameters.iter().fold(
        Node(Locale, Command.Verb, (Command.Label)()),
        |Verb, Parameter| {
            let Verb = Verb.arg(ParameterArgument(Locale, Parameter));
            if Parameter.Needs.is_empty() {
                return Verb;
            }
            Verb.group(
                clap::ArgGroup::new(Needed(Parameter))
                    .args(Parameter.Needs)
                    .multiple(true),
            )
        },
    )
}
/// The parser of one noun with all of its verbs, as the terminal's text
/// commands and the full command line both use it.
pub fn Noun(Locale: &Locale, Name: &str) -> Command {
    let Noun = NounTable
        .iter()
        .find(|Noun| Noun.Name == Name)
        .expect("Declared noun");
    Commands.iter().filter(|Command| Command.Noun == Name).fold(
        Node(Locale, Noun.Name, (Noun.Label)()).subcommand_required(true),
        |Noun, Command| Noun.subcommand(Verb(Locale, Command)),
    )
}
/// An option every command accepts.
pub(super) struct Global {
    pub Name: &'static str,
    pub Short: Option<char>,
    /// Whether the option takes a value.
    pub Value: bool,
    pub Label: super::Commands::Label,
}
const fn Global(Name: &'static str, Value: bool, Label: super::Commands::Label) -> Global {
    Global {
        Name,
        Short: None,
        Value,
        Label,
    }
}
/// The global options, in the order help lists them. `help` is answered by
/// the help renderer before a line is parsed.
pub(super) const Globals: &[Global] = &[
    Global("Server", true, || M::Server),
    Global("KeyFile", true, || M::KeyFile),
    Global("Lang", true, || M::Language),
    Global("AutoCompact", true, || M::AutocompactOption),
    Global {
        Short: Some('y'),
        ..Global("ApproveAll", false, || M::ApprovalModeOption)
    },
    Global("Auto", false, || M::AutoModeOption),
    Global("Anonymous", false, || M::AnonymousOption),
    Global("Json", false, || M::JsonOutput),
    Global {
        Short: Some('h'),
        ..Global("Help", false, || M::Help)
    },
    Global {
        Short: Some('V'),
        ..Global("Version", false, || M::Version)
    },
];
pub(super) fn Cli(Locale: &Locale) -> Command {
    let Root = Globals
        .iter()
        // `node` declares the help option of every command.
        .filter(|Global| Global.Name != "Help")
        .fold(
            Node(Locale, "armillary", M::AppAbout).display_name("Armillary CLI"),
            |Root, Global| {
                let mut Argument = Argument(Locale, Global.Name, (Global.Label)())
                    .long(Global.Name)
                    // The version is asked of the program, not of a command.
                    .global(Global.Name != "Version");
                if let Some(Short) = Global.Short {
                    Argument = Argument.short(Short);
                }
                if !Global.Value {
                    Argument = Argument.action(ArgAction::SetTrue);
                }
                Root.arg(Argument)
            },
        );
    NounTable.iter().fold(Root, |Root, Entry| {
        Root.subcommand(Noun(Locale, Entry.Name))
    })
}
pub(super) fn Value<'a>(Matches: &'a ArgMatches, Key: &str) -> Result<&'a str> {
    Matches
        .get_one::<String>(Key)
        .map(String::as_str)
        .ok_or_else(|| Failure::New("Argument.Missing", Key))
}
/// The number an optional argument gives, or the default its command declares.
pub(super) fn Number(Matches: &ArgMatches, Key: &str, Default: u64) -> Result<u64> {
    Matches.get_one::<String>(Key).map_or(Ok(Default), |Text| {
        Text.parse()
            .map_err(|_| Failure::New("Argument.Number", Key))
    })
}
/// The control values `--control name=value` options give. A value that
/// reads as a JSON number or boolean is that value; any other value is text.
/// JSON objects, lists and null are refused.
pub(super) fn ControlValues(
    Matches: &ArgMatches,
) -> Result<Option<std::collections::BTreeMap<String, serde_json::Value>>> {
    // A command that declares no control option gives none.
    let Ok(Some(Pairs)) = Matches.try_get_many::<String>("Control") else {
        return Ok(None);
    };
    Pairs
        .map(|Pair| {
            let (Name, Text) = Pair
                .split_once('=')
                .ok_or_else(|| Failure::New("Argument.Control", Pair.clone()))?;
            let Value = match serde_json::from_str(Text) {
                Ok(Value) => Value,
                Err(_) => serde_json::Value::from(Text),
            };
            // A control value is a string, number, boolean or list of strings.
            let List = Value
                .as_array()
                .is_some_and(|Items| Items.iter().all(serde_json::Value::is_string));
            if Value.is_object() || (Value.is_array() && !List) || Value.is_null() {
                return Err(Failure::New("Argument.Control", Pair.clone()));
            }
            Ok((Name.to_owned(), Value))
        })
        .collect::<Result<_>>()
        .map(Some)
}
/// Whether a command line asks for JSON output, read before it is parsed so
/// that a line that does not parse is still answered in the requested form.
/// Arguments after `--` are values.
pub(super) fn JsonRequested(Arguments: &[String]) -> bool {
    Arguments
        .iter()
        .skip(1)
        .take_while(|Argument| *Argument != "--")
        .any(|Argument| Argument == "--Json")
}
/// The fault of a command line the parser refused. Its parameters name the
/// refused argument, value or command; its message is the parser's first line.
pub(super) fn UsageFault(Error: &clap::Error) -> Failure {
    use clap::error::{ContextKind, ContextValue};
    let Rendered = Error.to_string();
    // The parser's first line states the fault; usage and hints follow it.
    let Message = Rendered
        .lines()
        .next()
        .map_or_else(Default::default, |Line| Line.trim_start_matches("error: "));
    let mut Fault = Failure::New("Argument.Usage", super::Spelling::Message(Message));
    for (Kind, Name) in [
        (ContextKind::InvalidArg, "Argument"),
        (ContextKind::InvalidValue, "Value"),
        (ContextKind::InvalidSubcommand, "Command"),
    ] {
        match Error.get(Kind) {
            Some(ContextValue::String(Text)) => {
                Fault.Params[Name] = match Kind {
                    // What was typed stays as it was typed.
                    ContextKind::InvalidArg => super::Spelling::Message(Text),
                    _ => Text.clone(),
                }
                .into()
            }
            // The parser lists several arguments on the lines after its first.
            Some(ContextValue::Strings(Texts)) => {
                let Texts: Vec<_> = Texts
                    .iter()
                    .map(|Text| super::Spelling::Message(Text))
                    .collect();
                Fault.Details = format!("{} {}", Fault.Details, Texts.join(", "));
                Fault.Params[Name] = Texts.into();
            }
            _ => {}
        }
    }
    Fault
}
#[cfg(test)]
mod CandidateTests {
    use super::*;
    #[test]
    fn CandidateCommandsRequireExplicitDecisionsAndStableRecoveryKeysInAllLocales() {
        for Language in ["en", "zh-Hans", "la"] {
            let Locale = Locale::New(Language);
            let Digest = "a".repeat(64);
            let Args = [
                "armillary",
                "Candidate",
                "Recover",
                "Session",
                "Run",
                "Attempt",
                "--Digest",
                &Digest,
                "--Key",
                "Stable",
            ];
            let Matches = Cli(&Locale).try_get_matches_from(Args).unwrap();
            let Parsed =
                crate::Candidates::Parse(Matches.subcommand_matches("Candidate").unwrap(), "s")
                    .unwrap();
            assert!(
                matches!(Parsed, crate::Ports::CandidateCommand::Recover { Key, .. } if Key == "Stable")
            );
            assert!(Cli(&Locale).try_get_matches_from(&Args[..8]).is_err());
            assert!(
                Cli(&Locale)
                    .try_get_matches_from([
                        "armillary",
                        "Candidate",
                        "Choose",
                        "Session",
                        "Attempt",
                        "Candidate"
                    ])
                    .is_err()
            );
            let Matches = Cli(&Locale)
                .try_get_matches_from(["armillary", "Candidate", "List", "Session"])
                .unwrap();
            assert!(matches!(
                crate::Candidates::Parse(Matches.subcommand_matches("Candidate").unwrap(), "s")
                    .unwrap(),
                crate::Ports::CandidateCommand::List { After: 0, .. }
            ));
        }
    }
}

#[cfg(test)]
mod ModelEditorTests {
    use super::*;
    #[test]
    fn DraftJsonValueDoesNotShadowGlobalJsonOutputFlag() {
        for Language in ["en", "zh-Hans", "la"] {
            let Locale = Locale::New(Language);
            let Matches = Cli(&Locale)
                .try_get_matches_from([
                    "armillary",
                    "--Json",
                    "Draft",
                    "Set",
                    "/Parameters",
                    "{\"Native\":false}",
                ])
                .unwrap();
            assert!(Matches.get_flag("Json"));
            assert!(
                matches!(crate::ModelEditor::Parse(Matches.subcommand_matches("Draft").unwrap()).unwrap(),crate::ModelEditor::Action::Draft(crate::ModelEditor::DraftAction::Set{Value,..}) if Value["Native"]==false)
            );
        }
    }
}

#[cfg(test)]
mod GrammarTests {
    use super::*;
    use crate::App::Commands::{
        CatalogOperation, Find, JobOperation, Module, Operation, SessionOperation,
    };
    fn Operation(Arguments: &[&str]) -> Option<Operation> {
        let Matches = Cli(&Locale::New("en"))
            .try_get_matches_from(Arguments)
            .ok()?;
        let (Noun, Verbs) = Matches.subcommand()?;
        Find(Noun, Verbs.subcommand()?.0).map(|Command| Command.Operation)
    }
    #[test]
    fn DevicePairingRequiresIndependentTrustAndCannotTakeAnInlineGrant() {
        for Args in [
            vec!["Join", "--Endpoint", "router:8443", "--TrustFile", "keys"],
            vec![
                "Join",
                "--Endpoint",
                "router",
                "--TrustFile",
                "keys",
                "--PairingFile",
                "file",
                "--FromServer",
                "https://old",
            ],
            vec![
                "Connect",
                "--Endpoint",
                "wss://devices.example",
                "--FromEndpoint",
                "router",
                "--TrustFile",
                "keys",
            ],
            vec!["Startup", "On", "--Endpoint", "router"],
            vec!["Background", "On", "--Endpoint", "router"],
            vec!["Join", "--New"],
        ] {
            assert!(
                Operation(&[&["armillary", "Device"][..], &Args].concat()).is_some(),
                "{Args:?}"
            );
        }
        for Args in [
            vec!["Join", "--Endpoint", "router"],
            vec!["Join", "--PairingFile", "file"],
            vec![
                "Join",
                "--Endpoint",
                "router",
                "--TrustFile",
                "keys",
                "--New",
            ],
            vec!["Join", "--Grant", "secret"],
            vec!["Connect", "--FromEndpoint", "router"],
            vec!["Connect", "--Endpoint", "router", "--TrustFile", "keys"],
        ] {
            assert!(
                Operation(&[&["armillary", "Device"][..], &Args].concat()).is_none(),
                "{Args:?}"
            );
        }
    }
    #[test]
    fn CommandsAreNounThenVerbAndFormerSpellingsAreGone() {
        for (Arguments, Expected) in [
            (
                vec!["armillary", "Session", "List"],
                Operation::Session(SessionOperation::List),
            ),
            (
                vec![
                    "armillary",
                    "Run",
                    "Start",
                    "s",
                    "Hello",
                    "--AttemptOf",
                    "R",
                ],
                Operation::Session(SessionOperation::RunStart),
            ),
            (
                vec!["armillary", "Job", "Cancel", "s", "J"],
                Operation::Job(JobOperation::Cancel),
            ),
            (
                vec!["armillary", "Workflow", "Signal", "s", "J", "--File", "F"],
                Operation::Job(JobOperation::WorkflowSignal),
            ),
            (
                vec![
                    "armillary",
                    "Approval",
                    "Decide",
                    "A",
                    "Deny",
                    "--Digest",
                    "D",
                ],
                Operation::Session(SessionOperation::ApprovalDecide),
            ),
            (
                vec!["armillary", "Config", "Publish", "Recipes", "--File", "F"],
                Operation::Catalog(CatalogOperation::ConfigPublish),
            ),
            (
                vec!["armillary", "Research", "Collect", "--File", "F"],
                Operation::Module(Module::Research),
            ),
            (
                vec!["armillary", "--KeyFile", "t", "Session", "Open"],
                Operation::Session(SessionOperation::TerminalOpen),
            ),
        ] {
            assert_eq!(Operation(&Arguments), Some(Expected), "{Arguments:?}");
        }
        for (Arguments, Module) in [
            (
                vec!["armillary", "Credential", "Get", "managed:a"],
                Module::Credential,
            ),
            (
                vec!["armillary", "Research", "Collect", "s", "E", "A"],
                Module::Research,
            ),
        ] {
            assert_eq!(
                Operation(&Arguments),
                Some(Operation::Module(Module)),
                "{Arguments:?}"
            );
        }
        for Former in [
            vec!["armillary", "Terminal", "Open"],
            vec!["armillary", "Publication", "Retry"],
            vec!["armillary", "Instance", "Probe", "Backend"],
            vec!["armillary", "Model", "Catalogs"],
            vec!["armillary", "Model", "List", "Recipes"],
            vec!["armillary", "Model", "Begin", "Bindings", "Model", "1"],
            vec!["armillary", "Call", "Models"],
            vec!["armillary", "Call", "Model", "Model"],
            vec!["armillary", "Gateway", "List", "Routes"],
            vec!["armillary", "Gateway", "Get", "Routes", "Route", "1"],
            vec![
                "armillary",
                "Gateway",
                "Publish",
                "Routes",
                "--File",
                "F",
                "--Expected",
                "0",
            ],
            vec!["armillary", "Research", "List", "Recipes"],
            vec!["armillary", "Research", "Get", "Recipes", "R"],
            vec![
                "armillary",
                "Research",
                "Publish",
                "Recipes",
                "F",
                "--Expected",
                "0",
            ],
            vec!["armillary", "Draft", "Import", "Recipes", "0", "F"],
            vec!["armillary", "Draft", "Export", "F"],
            vec!["armillary", "Sessions"],
            vec!["armillary", "Send", "s", "Hello"],
            vec!["armillary", "cancel-job", "s", "J"],
            vec!["armillary", "Job", "s", "J"],
            vec!["armillary", "workflow-signal", "s", "J", "--File", "F"],
            vec!["armillary", "Approve", "A", "Deny"],
            vec!["armillary", "Approval", "Decide", "A", "Maybe"],
            vec!["armillary", "Config", "Recipes"],
            vec!["armillary", "Tui"],
            vec!["armillary", "Gateway", "credential-set", "R"],
            vec![
                "armillary",
                "Gateway",
                "SetCredential",
                "R",
                "--Expected",
                "0",
                "--Operation",
                "O",
            ],
            vec!["armillary", "Research", "CollectPage", "--File", "F"],
            vec!["armillary", "Research", "RetryPublish"],
            vec![
                "armillary",
                "Research",
                "Collect",
                "s",
                "E",
                "A",
                "--File",
                "F",
            ],
            vec!["armillary", "Research", "Collect", "s"],
        ] {
            assert_eq!(Operation(&Former), None, "{Former:?}");
        }
    }
    #[test]
    fn RetiredKebabCaseOptionSpellingsAreRejectedAsUnknownArguments() {
        for (Retired, Current) in [
            (
                vec!["armillary", "--token-file", "t", "Session", "List"],
                vec!["armillary", "--KeyFile", "t", "Session", "List"],
            ),
            (
                vec![
                    "armillary",
                    "Run",
                    "Start",
                    "s",
                    "Hello",
                    "--attempt-of",
                    "R",
                ],
                vec![
                    "armillary",
                    "Run",
                    "Start",
                    "s",
                    "Hello",
                    "--AttemptOf",
                    "R",
                ],
            ),
        ] {
            let Error = Cli(&Locale::New("en"))
                .try_get_matches_from(&Retired)
                .unwrap_err();
            assert_eq!(
                Error.kind(),
                clap::error::ErrorKind::UnknownArgument,
                "{Retired:?}"
            );
            assert!(Operation(&Current).is_some(), "{Current:?}");
        }
    }
    #[test]
    fn NoOptionOfAnyCommandIsSpelledInKebabOrSnakeCase() {
        fn Check(Command: &Command) {
            for Argument in Command.get_arguments() {
                let Spellings = Argument
                    .get_long_and_visible_aliases()
                    .into_iter()
                    .flatten()
                    .chain(Argument.get_all_aliases().into_iter().flatten());
                for Long in Spellings {
                    assert!(
                        !Long.contains(['-', '_']),
                        "{} --{Long}",
                        Command.get_name()
                    );
                }
            }
            for Nested in Command.get_subcommands() {
                assert!(Nested.get_all_aliases().next().is_none());
                Check(Nested);
            }
        }
        Check(&Cli(&Locale::New("en")));
    }
    #[test]
    fn TheObservingLocationIsTwoSignedNumbersOfDegreesWithinTheirLimits() {
        let Parsed = |Arguments: &[&str]| {
            let Line = [&["armillary", "Location", "Set"], Arguments].concat();
            let Matches = Cli(&Locale::New("en")).try_get_matches_from(Line).ok()?;
            let (_, Verbs) = Matches.subcommand()?;
            let (_, Values) = Verbs.subcommand()?;
            Some((
                Value(Values, "Latitude").ok()?.to_owned(),
                Value(Values, "Longitude").ok()?.to_owned(),
            ))
        };
        let Pair =
            |Latitude: &str, Longitude: &str| Some((Latitude.to_owned(), Longitude.to_owned()));
        assert_eq!(Parsed(&["46.2", "6.15"]), Pair("46.2", "6.15"));
        // A southern latitude and a western longitude begin with a minus sign.
        assert_eq!(Parsed(&["-33.9", "151.2"]), Pair("-33.9", "151.2"));
        assert_eq!(Parsed(&["40.7", "-74"]), Pair("40.7", "-74"));
        assert_eq!(Parsed(&["-90", "-180"]), Pair("-90", "-180"));
        for Refused in [
            &["90.1", "0"][..],
            &["0", "180.5"],
            &["-91", "0"],
            &["North", "0"],
            &["NaN", "0"],
            &["46.2"],
            &["46.2", "6.15", "400"],
        ] {
            assert_eq!(Parsed(Refused), None, "{Refused:?}");
        }
        assert_eq!(
            Operation(&["armillary", "Location", "Set", "-33.9", "151.2"]),
            Some(Operation::LocationSet)
        );
    }
    #[test]
    fn TheStageCommandsTakeTheNameOfAnElementAndShowTakesNoneForAll() {
        use crate::App::Commands::StageOperation;
        let Stage = |Arguments: &[&str]| {
            let Line = [&["armillary", "Stage"], Arguments].concat();
            Operation(&Line)
        };
        for (Arguments, Expected) in [
            (&["List"][..], StageOperation::List),
            (&["Show"], StageOperation::Show),
            (&["Show", "Dragon"], StageOperation::Show),
            (&["Enable", "Rainbow"], StageOperation::Enable),
            (&["Disable", "Ufo"], StageOperation::Disable),
        ] {
            assert_eq!(Stage(Arguments), Some(Operation::Stage(Expected)));
        }
        for Refused in [&["Show", "Moon"][..], &["Enable"], &["Disable", "Sun"]] {
            assert_eq!(Stage(Refused), None, "{Refused:?}");
        }
    }
    #[test]
    fn UsageFaultNamesTheRefusedArgumentValueOrCommand() {
        let Fault = |Arguments: &[&str]| {
            UsageFault(
                &Cli(&Locale::New("en"))
                    .try_get_matches_from(Arguments)
                    .unwrap_err(),
            )
        };
        let Unknown = Fault(&["armillary", "--token-file", "t", "Session", "List"]);
        assert_eq!(Unknown.Code, "Argument.Usage");
        assert_eq!(Unknown.Class, ArmillaryProtocol::FaultClass::Invalid);
        assert_eq!(Unknown.Params["Argument"], "--token-file");
        assert!(Unknown.Details.contains("--token-file"));
        assert!(!Unknown.Details.contains('\n') && !Unknown.Details.starts_with("error:"));
        let Value = Fault(&["armillary", "Approval", "Decide", "A", "Maybe"]);
        assert_eq!(Value.Params["Value"], "Maybe");
        assert!(Value.Details.contains("Maybe"));
        let Command = Fault(&["armillary", "Sessions"]);
        assert_eq!(Command.Params["Command"], "Sessions");
        let Missing = Fault(&["armillary", "Job", "Cancel", "s"]);
        assert_eq!(Missing.Params["Argument"], serde_json::json!(["<id>"]));
        assert!(Missing.Details.ends_with("<id>"), "{}", Missing.Details);
    }
    #[test]
    fn JsonRequestIsReadBeforeParsingAndStopsAtTheValueSeparator() {
        let Line = |Arguments: &[&str]| -> Vec<String> {
            Arguments.iter().map(|Text| Text.to_string()).collect()
        };
        assert!(JsonRequested(&Line(&["armillary", "--Json", "--Bogus"])));
        assert!(JsonRequested(&Line(&[
            "armillary",
            "Job",
            "List",
            "--Json"
        ])));
        assert!(!JsonRequested(&Line(&["armillary", "Job", "List"])));
        assert!(!JsonRequested(&Line(&[
            "armillary",
            "Run",
            "Start",
            "s",
            "--",
            "--Json"
        ])));
    }
}

#[cfg(test)]
mod ClientApiTests {
    use super::*;
    use serde_json::json;
    #[test]
    fn ControlsReadAsJsonOrTextAndClientApiCommandsParseInEveryLanguage() {
        for Language in ["en", "zh-Hans", "la"] {
            let Locale = Locale::New(Language);
            let Matches = Cli(&Locale)
                .try_get_matches_from([
                    "armillary",
                    "Call",
                    "Create",
                    "Pool",
                    "Hello",
                    "--Control",
                    "topK=23",
                    "--Control",
                    "thinking=false",
                    "--Control",
                    "effort=high",
                ])
                .unwrap();
            let (_, Call) = Matches.subcommand().unwrap();
            let (_, Create) = Call.subcommand().unwrap();
            assert_eq!(
                json!(ControlValues(Create).unwrap()),
                json!({"topK":23,"thinking":false,"effort":"high"})
            );
            let Refused = Cli(&Locale).try_get_matches_from([
                "armillary",
                "Principal",
                "Create",
                "Reader",
                "--Name",
                "Reader",
                "--Scope",
                "Everything",
            ]);
            assert!(Refused.is_err());
            // A request file replaces the message.
            assert!(
                Cli(&Locale)
                    .try_get_matches_from([
                        "armillary",
                        "Call",
                        "Create",
                        "Pool",
                        "--File",
                        "r.json"
                    ])
                    .is_ok()
            );
            assert!(
                Cli(&Locale)
                    .try_get_matches_from(["armillary", "Call", "Create", "Pool"])
                    .is_err()
            );
        }
        let Matches = Cli(&Locale::New("en"))
            .try_get_matches_from([
                "armillary",
                "Run",
                "Start",
                "s",
                "Hi",
                "--Control",
                "Broken",
            ])
            .unwrap();
        let (_, Run) = Matches.subcommand().unwrap();
        let (_, Start) = Run.subcommand().unwrap();
        assert_eq!(ControlValues(Start).unwrap_err().Code, "Argument.Control");
        for Refused in ["stop=[1]", "budget={\"a\":1}", "seed=null"] {
            let Matches = Cli(&Locale::New("en"))
                .try_get_matches_from([
                    "armillary",
                    "Run",
                    "Start",
                    "s",
                    "Hi",
                    "--Control",
                    Refused,
                ])
                .unwrap();
            let (_, Run) = Matches.subcommand().unwrap();
            let (_, Start) = Run.subcommand().unwrap();
            assert_eq!(ControlValues(Start).unwrap_err().Code, "Argument.Control");
        }
        // A list of strings is a value, and `--set` reads as `--control`.
        let Matches = Cli(&Locale::New("en"))
            .try_get_matches_from([
                "armillary",
                "Run",
                "Start",
                "s",
                "Hi",
                "--Set",
                "stop=[\"END\"]",
            ])
            .unwrap();
        let (_, Run) = Matches.subcommand().unwrap();
        let (_, Start) = Run.subcommand().unwrap();
        assert_eq!(
            json!(ControlValues(Start).unwrap()),
            json!({"stop":["END"]})
        );
    }
}
