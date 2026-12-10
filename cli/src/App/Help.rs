//! Help, rendered from the command table: root help lists the nouns and the
//! global options, a noun's help its verbs, a verb's help its arguments and
//! its own options. The argument parser only parses.
use super::{
    Arguments::GLOBALS,
    Commands::{Accepts, COMMANDS, CommandSpec, Form, Group, NOUNS, Noun, Parameter},
};
use crate::{
    Locale,
    Messages::Message as M,
    Present::{Role, Row, Text, dim, plain, span, width},
};

const PROGRAM: &str = "armillary";
const INDENT: &str = "  ";
const GUTTER: usize = 2;
/// Choices beyond this many are listed on their own row.
const INLINE_CHOICES: usize = 6;

/// The words that stand for a noun and a verb.
pub(super) const SHORTCUTS: &[(&str, [&str; 2])] = &[
    ("update", ["client", "update"]),
    ("upgrade", ["client", "update"]),
    ("ssh", ["project", "ssh"]),
];
/// The positions of the words of a command line that are neither options nor
/// the values of global options. Arguments after `--` are values.
fn words(arguments: &[String]) -> impl Iterator<Item = usize> {
    let mut tokens = arguments
        .iter()
        .enumerate()
        .skip(1)
        .take_while(|(_, token)| *token != "--");
    std::iter::from_fn(move || {
        while let Some((index, token)) = tokens.next() {
            if let Some(name) = token.strip_prefix("--") {
                // A global option written apart from its value takes the next token.
                if GLOBALS
                    .iter()
                    .any(|global| global.value && global.name == name)
                {
                    tokens.next();
                }
            } else if !token.starts_with('-') {
                return Some(index);
            }
        }
        None
    })
}
/// A command line with the shortcut it begins with written in full.
pub(super) fn written(mut arguments: Vec<String>) -> Vec<String> {
    let first = words(&arguments).next();
    if let Some(index) = first
        && let Some((_, full)) = SHORTCUTS
            .iter()
            .find(|(shortcut, _)| *shortcut == arguments[index])
    {
        arguments.splice(index..=index, full.map(str::to_owned));
    }
    arguments
}
/// The noun and the verb a command line reaches, read without parsing it,
/// so that help and a refused line can name the command the person meant.
/// Arguments after `--` are values.
pub(super) fn reached(
    arguments: &[String],
) -> (Option<&'static Noun>, Option<&'static CommandSpec>) {
    let mut words = words(arguments).map(|index| arguments[index].as_str());
    let Some(entry) = words
        .next()
        .and_then(|word| NOUNS.iter().find(|entry| entry.name == word))
    else {
        return (None, None);
    };
    let verb = words
        .next()
        .and_then(|word| super::Commands::find(entry.name, word));
    (Some(entry), verb)
}
/// Whether a command line asks for help.
pub(super) fn requested(arguments: &[String]) -> bool {
    arguments
        .iter()
        .skip(1)
        .take_while(|argument| *argument != "--")
        .any(|argument| argument == "--help" || argument == "-h")
}
/// Help for the command a line reaches.
pub(super) fn of(locale: &Locale, arguments: &[String]) -> Text {
    match reached(arguments) {
        (_, Some(command)) => verb(locale, command),
        (Some(entry), None) => noun(locale, entry),
        (None, _) => root(locale),
    }
}

fn placeholder(parameter: &Parameter) -> String {
    if parameter.required {
        format!("<{}>", parameter.name)
    } else {
        format!("[{}]", parameter.name)
    }
}
fn positional(parameter: &Parameter) -> bool {
    matches!(parameter.form, Form::Positional)
}
/// An option as it is written: its name, and its value's name when it takes one.
fn optionText(parameter: &Parameter) -> String {
    match parameter.form {
        Form::Flag => format!("--{}", parameter.name),
        // Control values are written `--set name=value`; `--control` stays accepted.
        Form::Repeated if parameter.name == "control" => "--set, --control <control>".into(),
        _ => format!("--{0} <{0}>", parameter.name),
    }
}
/// The arguments of a command on one line: positional arguments in order,
/// then required options, then a marker when optional ones exist.
fn signature(locale: &Locale, command: &CommandSpec) -> String {
    let mut parts: Vec<String> = command
        .parameters
        .iter()
        .filter(|parameter| positional(parameter))
        .map(placeholder)
        .collect();
    parts.extend(
        command
            .parameters
            .iter()
            .filter(|parameter| !positional(parameter) && parameter.required)
            .map(optionText),
    );
    if command
        .parameters
        .iter()
        .any(|parameter| !positional(parameter) && !parameter.required)
    {
        parts.push(format!("[{}]", locale.t(M::Options)));
    }
    parts.join(" ")
}
/// How a command is written, for help and for a refused command line.
pub(super) fn usage(locale: &Locale, command: &CommandSpec) -> String {
    let signature = signature(locale, command);
    let path = format!("{PROGRAM} {} {}", command.noun, command.verb);
    if signature.is_empty() {
        path
    } else {
        format!("{path} {signature}")
    }
}
/// How the verbs of a noun are written.
pub(super) fn nounUsage(locale: &Locale, entry: &Noun) -> String {
    format!(
        "{PROGRAM} {} <{}> [{}]",
        entry.name,
        locale.t(M::HelpAction),
        locale.t(M::Options)
    )
}
/// How any command is written.
pub(super) fn rootUsage(locale: &Locale) -> String {
    format!(
        "{PROGRAM} <{}> <{}> [{}]",
        locale.t(M::Commands),
        locale.t(M::HelpAction),
        locale.t(M::Options)
    )
}
/// The help command that describes the command a line reaches.
pub(super) fn helpCommand(arguments: &[String]) -> String {
    match reached(arguments) {
        (_, Some(command)) => format!("{PROGRAM} {} {} --help", command.noun, command.verb),
        (Some(entry), None) => format!("{PROGRAM} {} --help", entry.name),
        (None, _) => format!("{PROGRAM} --help"),
    }
}
/// The usage line of the command a line reaches.
pub(super) fn reachedUsage(locale: &Locale, arguments: &[String]) -> String {
    match reached(arguments) {
        (_, Some(command)) => usage(locale, command),
        (Some(entry), None) => nounUsage(locale, entry),
        (None, _) => rootUsage(locale),
    }
}

/// Indented rows of a name and its description, the names padded to the widest.
fn entries(text: &mut Text, entries: Vec<(Row, String)>) {
    let widest = entries
        .iter()
        .map(|(name, _)| width(name))
        .fold(0, usize::max);
    for (name, description) in entries {
        let mut row = vec![plain(INDENT)];
        let gap = widest - width(&name) + GUTTER;
        row.extend(name);
        if !description.is_empty() {
            row.push(plain(" ".repeat(gap)));
            row.push(plain(description));
        }
        text.row(row);
    }
}
fn usageRow(text: &mut Text, locale: &Locale, usage: String) {
    text.blank();
    text.row(vec![dim(locale.t(M::Usage)), plain(INDENT), plain(usage)]);
}
/// What a parameter accepts beyond its label: its default, and its choices
/// when they are few.
fn description(locale: &Locale, parameter: &Parameter) -> String {
    let mut text = locale.t((parameter.label)());
    if let Accepts::Choice(values) = parameter.accepts
        && values.len() <= INLINE_CHOICES
    {
        text.push_str(&format!(" [{}]", values.join("|")));
    }
    if let Some(value) = parameter.default {
        text.push_str(&format!(" ({})", locale.t(M::HelpDefault { value })));
    }
    text
}
/// Choices too many for the description, on rows of their own.
fn choices(text: &mut Text, parameters: &[&Parameter]) {
    for parameter in parameters {
        if let Accepts::Choice(values) = parameter.accepts
            && values.len() > INLINE_CHOICES
        {
            text.blank();
            text.row(vec![dim(placeholder(parameter).replace(['[', ']'], ""))]);
            text.row(vec![plain(INDENT), plain(values.join(", "))]);
        }
    }
}

fn shortcuts() -> String {
    SHORTCUTS
        .iter()
        .map(|row| row.0)
        .collect::<Vec<_>>()
        .join(", ")
}
pub(super) fn root(locale: &Locale) -> Text {
    let mut text = Text::default();
    text.row(vec![
        span("Armillary CLI", Role::Accent),
        dim(format!(" {}", env!("CARGO_PKG_VERSION"))),
    ]);
    text.line(locale.t(M::AppAbout));
    usageRow(&mut text, locale, rootUsage(locale));
    text.line(locale.t(M::RootOpens));
    for group in Group::ORDER {
        text.heading(locale.t(group.label()));
        entries(
            &mut text,
            NOUNS
                .iter()
                .filter(|entry| entry.group == group)
                .map(|entry| (entry.name.to_owned(), (entry.label)()))
                .chain((group == Group::Client).then(|| (shortcuts(), M::UpdateCommand)))
                .map(|(name, label)| (vec![span(name, Role::Strong)], locale.t(label)))
                .collect(),
        );
    }
    text.heading(locale.t(M::HelpGlobalOptions));
    entries(
        &mut text,
        GLOBALS
            .iter()
            .map(|global| {
                let short = match global.short {
                    Some(short) => format!("-{short}, "),
                    None => "    ".into(),
                };
                let value = if global.value {
                    format!(" <{}>", global.name)
                } else {
                    String::new()
                };
                (
                    vec![plain(format!("{short}--{}{value}", global.name))],
                    locale.t((global.label)()),
                )
            })
            .collect(),
    );
    text.heading(locale.t(M::HelpExamples));
    for line in locale.t(M::CliExamples).lines() {
        text.row(vec![plain(INDENT), plain(line.trim())]);
    }
    text.summary(locale.t(M::HelpMore {
        command: &format!("{PROGRAM} <{}>", locale.t(M::Commands)),
    }));
    text
}
pub(super) fn noun(locale: &Locale, entry: &Noun) -> Text {
    let mut text = Text::default();
    text.row(vec![
        span(format!("{PROGRAM} {}", entry.name), Role::Accent),
        dim(format!(" — {}", locale.t((entry.label)()))),
    ]);
    usageRow(&mut text, locale, nounUsage(locale, entry));
    text.heading(locale.t(M::HelpAction));
    entries(
        &mut text,
        COMMANDS
            .iter()
            .filter(|command| command.noun == entry.name)
            .map(|command| {
                let signature = signature(locale, command);
                let mut name = vec![span(command.verb, Role::Strong)];
                if !signature.is_empty() {
                    name.push(dim(format!(" {signature}")));
                }
                (name, locale.t((command.label)()))
            })
            .collect(),
    );
    text.summary(locale.t(M::HelpMore {
        command: &format!("{PROGRAM} {} <{}>", entry.name, locale.t(M::HelpAction)),
    }));
    text
}
pub(super) fn verb(locale: &Locale, command: &CommandSpec) -> Text {
    let mut text = Text::default();
    text.row(vec![
        span(
            format!("{PROGRAM} {} {}", command.noun, command.verb),
            Role::Accent,
        ),
        dim(format!(" — {}", locale.t((command.label)()))),
    ]);
    usageRow(&mut text, locale, usage(locale, command));
    let (arguments, options): (Vec<&Parameter>, Vec<&Parameter>) = command
        .parameters
        .iter()
        .partition(|parameter| positional(parameter));
    if !arguments.is_empty() {
        text.heading(locale.t(M::HelpArguments));
        entries(
            &mut text,
            arguments
                .iter()
                .map(|parameter| {
                    (
                        vec![plain(placeholder(parameter))],
                        description(locale, parameter),
                    )
                })
                .collect(),
        );
    }
    if !options.is_empty() {
        text.heading(locale.t(M::Options));
        entries(
            &mut text,
            options
                .iter()
                .map(|parameter| {
                    (
                        vec![plain(optionText(parameter))],
                        description(locale, parameter),
                    )
                })
                .collect(),
        );
    }
    choices(
        &mut text,
        &arguments.into_iter().chain(options).collect::<Vec<_>>(),
    );
    text.summary(locale.t(M::HelpGlobalHint));
    text
}

#[cfg(test)]
mod Tests {
    use super::*;
    fn shown(text: &Text) -> String {
        text.rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|span| span.text.as_str())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
    fn line(arguments: &[&str]) -> Vec<String> {
        arguments.iter().map(|text| text.to_string()).collect()
    }
    #[test]
    fn helpListsEveryNounVerbArgumentAndOptionInEachLanguage() {
        for language in ["en", "zh-Hans", "la"] {
            let locale = Locale::new(language);
            let rootHelp = shown(&root(&locale));
            assert!(rootHelp.contains(&locale.t(M::RootOpens)));
            for global in GLOBALS {
                assert!(rootHelp.contains(&format!("--{}", global.name)));
            }
            for entry in NOUNS {
                assert!(
                    rootHelp.contains(&format!("  {} ", entry.name)),
                    "{}",
                    entry.name
                );
                let help = shown(&noun(&locale, entry));
                for command in COMMANDS.iter().filter(|command| command.noun == entry.name) {
                    assert!(
                        help.contains(&format!("\n  {}", command.verb)),
                        "{} {}",
                        entry.name,
                        command.verb
                    );
                    let detail = shown(&verb(&locale, command));
                    for parameter in command.parameters {
                        let written = if positional(parameter) {
                            placeholder(parameter)
                        } else {
                            optionText(parameter)
                        };
                        assert!(
                            detail.contains(&format!("\n  {written}")),
                            "{} {} {written}",
                            entry.name,
                            command.verb
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn verbHelpListsArgumentsInOrderAndLeavesGlobalOptionsToRootHelp() {
        let locale = Locale::new("en");
        let command = super::super::Commands::find("run", "start").unwrap();
        let help = shown(&verb(&locale, command));
        assert!(help.contains("armillary run start <session> <message> [Options]"));
        let session = help.find("\n  <session>").unwrap();
        let message = help.find("\n  <message>").unwrap();
        let detach = help.find("\n  --detach").unwrap();
        assert!(session < message && message < detach, "{help}");
        assert!(
            !help.contains("--server") && !help.contains("--json"),
            "{help}"
        );
        let decide = super::super::Commands::find("approval", "decide").unwrap();
        assert!(shown(&verb(&locale, decide)).contains("[approve|deny]"));
    }
    #[test]
    fn aShortcutIsWrittenInFullWhereItBeginsTheCommand() {
        let full = |arguments: &[&str]| written(line(arguments)).join(" ");
        assert_eq!(
            full(&["armillary", "--lang", "update", "upgrade", "--check"]),
            "armillary --lang update client update --check"
        );
        assert_eq!(
            full(&["armillary", "task", "update", "1"]),
            "armillary task update 1"
        );
    }
    #[test]
    fn theReachedCommandIsReadPastGlobalOptionsAndStopsAtValues() {
        let path = |arguments: &[&str]| {
            let (noun, verb) = reached(&line(arguments));
            (noun.map(|noun| noun.name), verb.map(|verb| verb.verb))
        };
        assert_eq!(path(&["armillary"]), (None, None));
        assert_eq!(path(&["armillary", "sesion", "list"]), (None, None));
        assert_eq!(
            path(&["armillary", "--server", "session", "job", "cancel", "s"]),
            (Some("job"), Some("cancel"))
        );
        assert_eq!(
            path(&["armillary", "--lang=en", "session", "--help"]),
            (Some("session"), None)
        );
        assert_eq!(
            path(&["armillary", "job", "frobnicate"]),
            (Some("job"), None)
        );
        assert_eq!(path(&["armillary", "--", "job", "list"]), (None, None));
        assert!(requested(&line(&["armillary", "job", "-h"])));
        assert!(!requested(&line(&[
            "armillary",
            "run",
            "start",
            "s",
            "--",
            "--help"
        ])));
        assert_eq!(
            helpCommand(&line(&["armillary", "job", "cancel", "s"])),
            "armillary job cancel --help"
        );
        assert_eq!(
            reachedUsage(
                &Locale::new("en"),
                &line(&["armillary", "job", "cancel", "s"])
            ),
            "armillary job cancel <session> <id>"
        );
    }
}
