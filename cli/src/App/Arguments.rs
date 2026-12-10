//! Builds the argument parser and help output from the command table.
use super::Commands::{Accepts, COMMANDS, CommandSpec, Form, NOUNS, Parameter};
use crate::{
    Locale,
    Messages::Message as M,
    Transport::{Failure, Result},
};
use clap::{Arg, ArgAction, ArgMatches, Command};

fn argument(locale: &Locale, name: &'static str, label: M<'_>) -> Arg {
    Arg::new(name).help(locale.t(label))
}
fn node(locale: &Locale, name: &'static str, label: M<'_>) -> Command {
    Command::new(name)
        .about(locale.t(label))
        .disable_help_flag(true)
        .disable_help_subcommand(true)
        .help_template(format!(
            "Armillary CLI\n{{about}}\n\n{}: {{usage}}\n\n{{all-args}}{{after-help}}",
            locale.t(M::Usage)
        ))
        .subcommand_help_heading(locale.t(M::Commands))
        .next_help_heading(locale.t(M::Options))
        .arg(
            argument(locale, "help", M::Help)
                .long("help")
                .short('h')
                .action(ArgAction::Help),
        )
}
fn decimal(least: u64) -> clap::builder::ValueParser {
    clap::builder::ValueParser::new(move |text: &str| {
        text.parse::<u64>()
            .ok()
            .filter(|number| *number >= least)
            .map(|_| text.to_string())
            .ok_or("Invalid decimal number")
    })
}
fn degrees(limit: f64) -> clap::builder::ValueParser {
    clap::builder::ValueParser::new(move |text: &str| {
        text.parse::<f64>()
            .ok()
            .filter(|degrees| degrees.abs() <= limit)
            .map(|_| text.to_string())
            .ok_or("Invalid number of degrees")
    })
}
fn parameterArgument(locale: &Locale, parameter: &Parameter) -> Arg {
    let mut argument = argument(locale, parameter.name, (parameter.label)());
    argument = match parameter.form {
        Form::Positional => argument,
        Form::Option => argument.long(parameter.name),
        Form::Flag => argument.long(parameter.name).action(ArgAction::SetTrue),
        // `--set name=value` reads as the Session settings command does.
        Form::Repeated if parameter.name == "control" => argument
            .long(parameter.name)
            .visible_alias("set")
            .action(ArgAction::Append),
        Form::Repeated => argument.long(parameter.name).action(ArgAction::Append),
    };
    argument = match parameter.accepts {
        Accepts::Text => argument,
        Accepts::Number(least) => argument.value_parser(decimal(least)),
        Accepts::Choice(values) => argument.value_parser(values.to_vec()),
        // A southern latitude or a western longitude begins with a minus sign.
        Accepts::Degrees(limit) => argument
            .value_parser(degrees(limit))
            .allow_negative_numbers(true),
        Accepts::MemoryOperation => argument.value_parser(
            ArmillaryProtocol::MemoryOperations
                .iter()
                .map(|operation| operation.0)
                .collect::<Vec<_>>(),
        ),
    };
    if let Some(value) = parameter.default {
        argument = argument.default_value(value);
    }
    if let Some(other) = parameter.unless {
        argument = argument.required_unless_present(other);
    }
    argument
        .required(parameter.required)
        .conflicts_with_all(parameter.conflicts)
        .requires_ifs(parameter.requires.iter().map(|other| {
            (
                clap::builder::ArgPredicate::IsPresent,
                clap::Id::from(*other),
            )
        }))
}
fn verb(locale: &Locale, command: &CommandSpec) -> Command {
    command.parameters.iter().fold(
        node(locale, command.verb, (command.label)()),
        |verb, parameter| verb.arg(parameterArgument(locale, parameter)),
    )
}
/// The parser of one noun with all of its verbs, as the terminal's text
/// commands and the full command line both use it.
pub fn noun(locale: &Locale, name: &str) -> Command {
    let noun = NOUNS
        .iter()
        .find(|noun| noun.name == name)
        .expect("Declared noun");
    COMMANDS.iter().filter(|command| command.noun == name).fold(
        node(locale, noun.name, (noun.label)()).subcommand_required(true),
        |noun, command| noun.subcommand(verb(locale, command)),
    )
}
/// An option every command accepts.
pub(super) struct Global {
    pub name: &'static str,
    pub short: Option<char>,
    /// Whether the option takes a value.
    pub value: bool,
    pub label: super::Commands::Label,
}
const fn global(name: &'static str, value: bool, label: super::Commands::Label) -> Global {
    Global {
        name,
        short: None,
        value,
        label,
    }
}
/// The global options, in the order help lists them. `help` is answered by
/// the help renderer before a line is parsed.
pub(super) const GLOBALS: &[Global] = &[
    global("server", true, || M::Server),
    global("keyFile", true, || M::KeyFile),
    global("local", true, || M::LocalConfig),
    global("lang", true, || M::Language),
    global("autocompact", true, || M::AutocompactOption),
    Global {
        short: Some('y'),
        ..global("approveAll", false, || M::ApprovalModeOption)
    },
    global("auto", false, || M::AutoModeOption),
    global("anonymous", false, || M::AnonymousOption),
    global("json", false, || M::JsonOutput),
    Global {
        short: Some('h'),
        ..global("help", false, || M::Help)
    },
    Global {
        short: Some('V'),
        ..global("version", false, || M::Version)
    },
];
pub(super) fn cli(locale: &Locale) -> Command {
    let root = GLOBALS
        .iter()
        // `node` declares the help option of every command.
        .filter(|global| global.name != "help")
        .fold(
            node(locale, "armillary", M::AppAbout).display_name("Armillary CLI"),
            |root, global| {
                let mut argument = argument(locale, global.name, (global.label)())
                    .long(global.name)
                    // The version is asked of the program, not of a command.
                    .global(global.name != "version");
                if let Some(short) = global.short {
                    argument = argument.short(short);
                }
                if !global.value {
                    argument = argument.action(ArgAction::SetTrue);
                }
                if global.name == "local" {
                    argument = argument.conflicts_with_all(["server", "keyFile"]);
                }
                root.arg(argument)
            },
        );
    NOUNS.iter().fold(root, |root, entry| {
        root.subcommand(noun(locale, entry.name))
    })
}
pub(super) fn value<'a>(matches: &'a ArgMatches, key: &str) -> Result<&'a str> {
    matches
        .get_one::<String>(key)
        .map(String::as_str)
        .ok_or_else(|| Failure::new("argument.missing", key))
}
/// The number an optional argument gives, or the default its command declares.
pub(super) fn number(matches: &ArgMatches, key: &str, default: u64) -> Result<u64> {
    matches
        .get_one::<String>(key)
        .map(|text| {
            text.parse()
                .map_err(|_| Failure::new("argument.number", key))
        })
        .unwrap_or(Ok(default))
}
/// The control values `--control name=value` options give. A value that
/// reads as a JSON number or boolean is that value; any other value is text.
/// JSON objects, lists and null are refused.
pub(super) fn controlValues(
    matches: &ArgMatches,
) -> Result<Option<std::collections::BTreeMap<String, serde_json::Value>>> {
    // A command that declares no control option gives none.
    let Ok(Some(pairs)) = matches.try_get_many::<String>("control") else {
        return Ok(None);
    };
    pairs
        .map(|pair| {
            let (name, text) = pair
                .split_once('=')
                .ok_or_else(|| Failure::new("argument.control", pair.clone()))?;
            let value = match serde_json::from_str(text) {
                Ok(value) => value,
                Err(_) => serde_json::Value::from(text),
            };
            // A control value is a string, number, boolean or list of strings.
            let list = value
                .as_array()
                .is_some_and(|items| items.iter().all(serde_json::Value::is_string));
            if value.is_object() || (value.is_array() && !list) || value.is_null() {
                return Err(Failure::new("argument.control", pair.clone()));
            }
            Ok((name.to_owned(), value))
        })
        .collect::<Result<_>>()
        .map(Some)
}
/// Whether a command line asks for JSON output, read before it is parsed so
/// that a line that does not parse is still answered in the requested form.
/// Arguments after `--` are values.
pub(super) fn jsonRequested(arguments: &[String]) -> bool {
    arguments
        .iter()
        .skip(1)
        .take_while(|argument| *argument != "--")
        .any(|argument| argument == "--json")
}
/// The fault of a command line the parser refused. Its parameters name the
/// refused argument, value or command; its message is the parser's first line.
pub(super) fn usageFault(error: &clap::Error) -> Failure {
    use clap::error::{ContextKind, ContextValue};
    let rendered = error.to_string();
    // The parser's first line states the fault; usage and hints follow it.
    let message = rendered
        .lines()
        .next()
        .map(|line| line.trim_start_matches("error: "))
        .unwrap_or_default();
    let mut fault = Failure::new("argument.usage", message);
    for (kind, name) in [
        (ContextKind::InvalidArg, "argument"),
        (ContextKind::InvalidValue, "value"),
        (ContextKind::InvalidSubcommand, "command"),
    ] {
        match error.get(kind) {
            Some(ContextValue::String(text)) => fault.params[name] = text.clone().into(),
            // The parser lists several arguments on the lines after its first.
            Some(ContextValue::Strings(texts)) => {
                fault.details = format!("{} {}", fault.details, texts.join(", "));
                fault.params[name] = texts.clone().into();
            }
            _ => {}
        }
    }
    fault
}
#[cfg(test)]
mod CandidateTests {
    use super::*;
    #[test]
    fn candidateCommandsRequireExplicitDecisionsAndStableRecoveryKeysInAllLocales() {
        for language in ["en", "zh-Hans", "la"] {
            let locale = Locale::new(language);
            let digest = "a".repeat(64);
            let args = [
                "armillary",
                "candidate",
                "recover",
                "session",
                "run",
                "attempt",
                "--digest",
                &digest,
                "--key",
                "stable",
            ];
            let matches = cli(&locale).try_get_matches_from(args).unwrap();
            let parsed =
                crate::Candidates::parse(matches.subcommand_matches("candidate").unwrap(), "s")
                    .unwrap();
            assert!(
                matches!(parsed, crate::Ports::CandidateCommand::Recover { key, .. } if key == "stable")
            );
            assert!(cli(&locale).try_get_matches_from(&args[..8]).is_err());
            assert!(
                cli(&locale)
                    .try_get_matches_from([
                        "armillary",
                        "candidate",
                        "choose",
                        "session",
                        "attempt",
                        "candidate"
                    ])
                    .is_err()
            );
            let matches = cli(&locale)
                .try_get_matches_from(["armillary", "candidate", "list", "session"])
                .unwrap();
            assert!(matches!(
                crate::Candidates::parse(matches.subcommand_matches("candidate").unwrap(), "s")
                    .unwrap(),
                crate::Ports::CandidateCommand::List { after: 0, .. }
            ));
        }
    }
}

#[cfg(test)]
mod ModelEditorTests {
    use super::*;
    #[test]
    fn draftJsonValueDoesNotShadowGlobalJsonOutputFlag() {
        for language in ["en", "zh-Hans", "la"] {
            let locale = Locale::new(language);
            let matches = cli(&locale)
                .try_get_matches_from([
                    "armillary",
                    "--json",
                    "draft",
                    "set",
                    "/parameters",
                    "{\"native\":false}",
                ])
                .unwrap();
            assert!(matches.get_flag("json"));
            assert!(
                matches!(crate::ModelEditor::parse(matches.subcommand_matches("draft").unwrap()).unwrap(),crate::ModelEditor::Action::Draft(crate::ModelEditor::DraftAction::Set{value,..}) if value["native"]==false)
            );
        }
    }
}

#[cfg(test)]
mod GrammarTests {
    use super::*;
    use crate::App::Commands::{
        CatalogOperation, JobOperation, Module, Operation, SessionOperation, find,
    };
    fn operation(arguments: &[&str]) -> Option<Operation> {
        let matches = cli(&Locale::new("en"))
            .try_get_matches_from(arguments)
            .ok()?;
        let (noun, verbs) = matches.subcommand()?;
        find(noun, verbs.subcommand()?.0).map(|command| command.operation)
    }
    #[test]
    fn commandsAreNounThenVerbAndFormerSpellingsAreGone() {
        for (arguments, expected) in [
            (
                vec!["armillary", "session", "list"],
                Operation::Session(SessionOperation::List),
            ),
            (
                vec![
                    "armillary",
                    "run",
                    "start",
                    "s",
                    "hello",
                    "--attemptOf",
                    "r",
                ],
                Operation::Session(SessionOperation::RunStart),
            ),
            (
                vec!["armillary", "job", "cancel", "s", "j"],
                Operation::Job(JobOperation::Cancel),
            ),
            (
                vec!["armillary", "workflow", "signal", "s", "j", "--file", "f"],
                Operation::Job(JobOperation::WorkflowSignal),
            ),
            (
                vec![
                    "armillary",
                    "approval",
                    "decide",
                    "a",
                    "deny",
                    "--digest",
                    "d",
                ],
                Operation::Session(SessionOperation::ApprovalDecide),
            ),
            (
                vec!["armillary", "config", "publish", "recipes", "--file", "f"],
                Operation::Catalog(CatalogOperation::ConfigPublish),
            ),
            (
                vec!["armillary", "research", "collect", "--file", "f"],
                Operation::Module(Module::Research),
            ),
            (
                vec!["armillary", "--keyFile", "t", "session", "open"],
                Operation::Session(SessionOperation::TerminalOpen),
            ),
        ] {
            assert_eq!(operation(&arguments), Some(expected), "{arguments:?}");
        }
        for (arguments, module) in [
            (
                vec!["armillary", "credential", "get", "managed:a"],
                Module::Credential,
            ),
            (
                vec!["armillary", "research", "collect", "s", "e", "a"],
                Module::Research,
            ),
        ] {
            assert_eq!(
                operation(&arguments),
                Some(Operation::Module(module)),
                "{arguments:?}"
            );
        }
        for former in [
            vec!["armillary", "terminal", "open"],
            vec!["armillary", "publication", "retry"],
            vec!["armillary", "instance", "probe", "backend"],
            vec!["armillary", "model", "catalogs"],
            vec!["armillary", "model", "list", "recipes"],
            vec!["armillary", "model", "begin", "bindings", "model", "1"],
            vec!["armillary", "call", "models"],
            vec!["armillary", "call", "model", "model"],
            vec!["armillary", "gateway", "list", "routes"],
            vec!["armillary", "gateway", "get", "routes", "route", "1"],
            vec![
                "armillary",
                "gateway",
                "publish",
                "routes",
                "--file",
                "f",
                "--expected",
                "0",
            ],
            vec!["armillary", "research", "list", "recipes"],
            vec!["armillary", "research", "get", "recipes", "r"],
            vec![
                "armillary",
                "research",
                "publish",
                "recipes",
                "f",
                "--expected",
                "0",
            ],
            vec!["armillary", "draft", "import", "recipes", "0", "f"],
            vec!["armillary", "draft", "export", "f"],
            vec!["armillary", "sessions"],
            vec!["armillary", "send", "s", "hello"],
            vec!["armillary", "cancel-job", "s", "j"],
            vec!["armillary", "job", "s", "j"],
            vec!["armillary", "workflow-signal", "s", "j", "--file", "f"],
            vec!["armillary", "approve", "a", "deny"],
            vec!["armillary", "approval", "decide", "a", "maybe"],
            vec!["armillary", "config", "recipes"],
            vec!["armillary", "tui"],
            vec!["armillary", "gateway", "credential-set", "r"],
            vec![
                "armillary",
                "gateway",
                "setCredential",
                "r",
                "--expected",
                "0",
                "--operation",
                "o",
            ],
            vec!["armillary", "research", "collectPage", "--file", "f"],
            vec!["armillary", "research", "retryPublish"],
            vec![
                "armillary",
                "research",
                "collect",
                "s",
                "e",
                "a",
                "--file",
                "f",
            ],
            vec!["armillary", "research", "collect", "s"],
        ] {
            assert_eq!(operation(&former), None, "{former:?}");
        }
    }
    #[test]
    fn retiredKebabCaseOptionSpellingsAreRejectedAsUnknownArguments() {
        for (retired, current) in [
            (
                vec!["armillary", "--token-file", "t", "session", "list"],
                vec!["armillary", "--keyFile", "t", "session", "list"],
            ),
            (
                vec![
                    "armillary",
                    "run",
                    "start",
                    "s",
                    "hello",
                    "--attempt-of",
                    "r",
                ],
                vec![
                    "armillary",
                    "run",
                    "start",
                    "s",
                    "hello",
                    "--attemptOf",
                    "r",
                ],
            ),
        ] {
            let error = cli(&Locale::new("en"))
                .try_get_matches_from(&retired)
                .unwrap_err();
            assert_eq!(
                error.kind(),
                clap::error::ErrorKind::UnknownArgument,
                "{retired:?}"
            );
            assert!(operation(&current).is_some(), "{current:?}");
        }
    }
    #[test]
    fn noOptionOfAnyCommandIsSpelledInKebabOrSnakeCase() {
        fn check(command: &Command) {
            for argument in command.get_arguments() {
                let spellings = argument
                    .get_long_and_visible_aliases()
                    .into_iter()
                    .flatten()
                    .chain(argument.get_all_aliases().into_iter().flatten());
                for long in spellings {
                    assert!(
                        !long.contains(['-', '_']),
                        "{} --{long}",
                        command.get_name()
                    );
                }
            }
            for nested in command.get_subcommands() {
                assert!(nested.get_all_aliases().next().is_none());
                check(nested);
            }
        }
        check(&cli(&Locale::new("en")));
    }
    #[test]
    fn theObservingLocationIsTwoSignedNumbersOfDegreesWithinTheirLimits() {
        let parsed = |arguments: &[&str]| {
            let line = [&["armillary", "location", "set"], arguments].concat();
            let matches = cli(&Locale::new("en")).try_get_matches_from(line).ok()?;
            let (_, verbs) = matches.subcommand()?;
            let (_, values) = verbs.subcommand()?;
            Some((
                value(values, "latitude").ok()?.to_owned(),
                value(values, "longitude").ok()?.to_owned(),
            ))
        };
        let pair =
            |latitude: &str, longitude: &str| Some((latitude.to_owned(), longitude.to_owned()));
        assert_eq!(parsed(&["46.2", "6.15"]), pair("46.2", "6.15"));
        // A southern latitude and a western longitude begin with a minus sign.
        assert_eq!(parsed(&["-33.9", "151.2"]), pair("-33.9", "151.2"));
        assert_eq!(parsed(&["40.7", "-74"]), pair("40.7", "-74"));
        assert_eq!(parsed(&["-90", "-180"]), pair("-90", "-180"));
        for refused in [
            &["90.1", "0"][..],
            &["0", "180.5"],
            &["-91", "0"],
            &["north", "0"],
            &["NaN", "0"],
            &["46.2"],
            &["46.2", "6.15", "400"],
        ] {
            assert_eq!(parsed(refused), None, "{refused:?}");
        }
        assert_eq!(
            operation(&["armillary", "location", "set", "-33.9", "151.2"]),
            Some(Operation::LocationSet)
        );
    }
    #[test]
    fn theStageCommandsTakeTheNameOfAnElementAndShowTakesNoneForAll() {
        use crate::App::Commands::StageOperation;
        let stage = |arguments: &[&str]| {
            let line = [&["armillary", "stage"], arguments].concat();
            operation(&line)
        };
        for (arguments, expected) in [
            (&["list"][..], StageOperation::List),
            (&["show"], StageOperation::Show),
            (&["show", "dragon"], StageOperation::Show),
            (&["enable", "rainbow"], StageOperation::Enable),
            (&["disable", "ufo"], StageOperation::Disable),
        ] {
            assert_eq!(stage(arguments), Some(Operation::Stage(expected)));
        }
        for refused in [&["show", "moon"][..], &["enable"], &["disable", "sun"]] {
            assert_eq!(stage(refused), None, "{refused:?}");
        }
    }
    #[test]
    fn usageFaultNamesTheRefusedArgumentValueOrCommand() {
        let fault = |arguments: &[&str]| {
            usageFault(
                &cli(&Locale::new("en"))
                    .try_get_matches_from(arguments)
                    .unwrap_err(),
            )
        };
        let unknown = fault(&["armillary", "--token-file", "t", "session", "list"]);
        assert_eq!(unknown.code, "argument.usage");
        assert_eq!(unknown.class, ArmillaryProtocol::FaultClass::Invalid);
        assert_eq!(unknown.params["argument"], "--token-file");
        assert!(unknown.details.contains("--token-file"));
        assert!(!unknown.details.contains('\n') && !unknown.details.starts_with("error:"));
        let value = fault(&["armillary", "approval", "decide", "a", "maybe"]);
        assert_eq!(value.params["value"], "maybe");
        assert!(value.details.contains("maybe"));
        let command = fault(&["armillary", "sessions"]);
        assert_eq!(command.params["command"], "sessions");
        let missing = fault(&["armillary", "job", "cancel", "s"]);
        assert_eq!(missing.params["argument"], serde_json::json!(["<id>"]));
        assert!(missing.details.ends_with("<id>"), "{}", missing.details);
    }
    #[test]
    fn jsonRequestIsReadBeforeParsingAndStopsAtTheValueSeparator() {
        let line = |arguments: &[&str]| -> Vec<String> {
            arguments.iter().map(|text| text.to_string()).collect()
        };
        assert!(jsonRequested(&line(&["armillary", "--json", "--bogus"])));
        assert!(jsonRequested(&line(&[
            "armillary",
            "job",
            "list",
            "--json"
        ])));
        assert!(!jsonRequested(&line(&["armillary", "job", "list"])));
        assert!(!jsonRequested(&line(&[
            "armillary",
            "run",
            "start",
            "s",
            "--",
            "--json"
        ])));
    }
}

#[cfg(test)]
mod ClientApiTests {
    use super::*;
    use serde_json::json;
    #[test]
    fn controlsReadAsJsonOrTextAndClientApiCommandsParseInEveryLanguage() {
        for language in ["en", "zh-Hans", "la"] {
            let locale = Locale::new(language);
            let matches = cli(&locale)
                .try_get_matches_from([
                    "armillary",
                    "call",
                    "create",
                    "pool",
                    "hello",
                    "--control",
                    "topK=23",
                    "--control",
                    "thinking=false",
                    "--control",
                    "effort=high",
                ])
                .unwrap();
            let (_, call) = matches.subcommand().unwrap();
            let (_, create) = call.subcommand().unwrap();
            assert_eq!(
                json!(controlValues(create).unwrap()),
                json!({"topK":23,"thinking":false,"effort":"high"})
            );
            let refused = cli(&locale).try_get_matches_from([
                "armillary",
                "principal",
                "create",
                "reader",
                "--name",
                "Reader",
                "--scope",
                "everything",
            ]);
            assert!(refused.is_err());
            // A request file replaces the message.
            assert!(
                cli(&locale)
                    .try_get_matches_from([
                        "armillary",
                        "call",
                        "create",
                        "pool",
                        "--file",
                        "r.json"
                    ])
                    .is_ok()
            );
            assert!(
                cli(&locale)
                    .try_get_matches_from(["armillary", "call", "create", "pool"])
                    .is_err()
            );
        }
        let matches = cli(&Locale::new("en"))
            .try_get_matches_from([
                "armillary",
                "run",
                "start",
                "s",
                "hi",
                "--control",
                "broken",
            ])
            .unwrap();
        let (_, run) = matches.subcommand().unwrap();
        let (_, start) = run.subcommand().unwrap();
        assert_eq!(controlValues(start).unwrap_err().code, "argument.control");
        for refused in ["stop=[1]", "budget={\"a\":1}", "seed=null"] {
            let matches = cli(&Locale::new("en"))
                .try_get_matches_from([
                    "armillary",
                    "run",
                    "start",
                    "s",
                    "hi",
                    "--control",
                    refused,
                ])
                .unwrap();
            let (_, run) = matches.subcommand().unwrap();
            let (_, start) = run.subcommand().unwrap();
            assert_eq!(controlValues(start).unwrap_err().code, "argument.control");
        }
        // A list of strings is a value, and `--set` reads as `--control`.
        let matches = cli(&Locale::new("en"))
            .try_get_matches_from([
                "armillary",
                "run",
                "start",
                "s",
                "hi",
                "--set",
                "stop=[\"END\"]",
            ])
            .unwrap();
        let (_, run) = matches.subcommand().unwrap();
        let (_, start) = run.subcommand().unwrap();
        assert_eq!(
            json!(controlValues(start).unwrap()),
            json!({"stop":["END"]})
        );
    }
}
