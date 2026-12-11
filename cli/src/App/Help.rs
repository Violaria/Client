//! Help, rendered from the command table: root help lists the nouns and the
//! global options, a noun's help its verbs, a verb's help its arguments and
//! its own options. The argument parser only parses.
use super::{
    Arguments::Globals,
    Commands::{Accepts, CommandSpec, Commands, Form, Group, Noun, NounTable, Parameter},
};
use crate::{
    Locale,
    Messages::Message as M,
    Present::{Dim, Plain, Role, Row, Span, Text, Width},
};

const Program: &str = "armillary";
const Indent: &str = "  ";
const Gutter: usize = 2;
/// Choices beyond this many are listed on their own row.
const InlineChoices: usize = 6;

/// The words that stand for a noun and a verb.
pub(super) const ShortcutRows: &[(&str, [&str; 2])] = &[
    ("Update", ["Client", "Update"]),
    ("Upgrade", ["Client", "Update"]),
    ("Ssh", ["Project", "Ssh"]),
];
/// The positions of the words of a command line that are neither options nor
/// the values of global options. Arguments after `--` are values.
pub(super) fn Words(Arguments: &[String]) -> impl Iterator<Item = usize> {
    let mut Tokens = Arguments
        .iter()
        .enumerate()
        .skip(1)
        .take_while(|(_, Token)| *Token != "--");
    std::iter::from_fn(move || {
        while let Some((Index, Token)) = Tokens.next() {
            if let Some(Name) = Token.strip_prefix("--") {
                // A global option written apart from its value takes the next token.
                if Globals
                    .iter()
                    .any(|Global| Global.Value && Global.Name == Name)
                {
                    Tokens.next();
                }
            } else if !Token.starts_with('-') {
                return Some(Index);
            }
        }
        None
    })
}
/// A command line with the shortcut it begins with written in full.
pub(super) fn Written(mut Arguments: Vec<String>) -> Vec<String> {
    let First = Words(&Arguments).next();
    if let Some(Index) = First
        && let Some((_, Full)) = ShortcutRows
            .iter()
            .find(|(Shortcut, _)| Shortcut.eq_ignore_ascii_case(&Arguments[Index]))
    {
        Arguments.splice(Index..=Index, Full.map(str::to_owned));
    }
    super::Spelling::Line(Arguments)
}
/// The noun and the verb a command line reaches, read without parsing it,
/// so that help and a refused line can name the command the person meant.
/// Arguments after `--` are values.
pub(super) fn Reached(
    Arguments: &[String],
) -> (Option<&'static Noun>, Option<&'static CommandSpec>) {
    let mut Words = Words(Arguments).map(|Index| Arguments[Index].as_str());
    let Some(Entry) = Words
        .next()
        .and_then(|Word| NounTable.iter().find(|Entry| Entry.Name == Word))
    else {
        return (None, None);
    };
    let Verb = Words
        .next()
        .and_then(|Word| super::Commands::Find(Entry.Name, Word));
    (Some(Entry), Verb)
}
/// Whether a command line asks for help.
pub(super) fn Requested(Arguments: &[String]) -> bool {
    Arguments
        .iter()
        .skip(1)
        .take_while(|Argument| *Argument != "--")
        .any(|Argument| Argument == "--Help" || Argument == "-h")
}
/// Help for the command a line reaches.
pub(super) fn Of(Locale: &Locale, Arguments: &[String]) -> Text {
    match Reached(Arguments) {
        (_, Some(Command)) => Verb(Locale, Command),
        (Some(Entry), None) => Noun(Locale, Entry),
        (None, _) => Root(Locale),
    }
}

fn Placeholder(Parameter: &Parameter) -> String {
    if Parameter.Required {
        format!("<{}>", Parameter.Name)
    } else {
        format!("[{}]", Parameter.Name)
    }
}
fn Positional(Parameter: &Parameter) -> bool {
    matches!(Parameter.Form, Form::Positional)
}
/// An option as it is written: its name, and its value's name when it takes one.
fn OptionText(Parameter: &Parameter) -> String {
    match Parameter.Form {
        Form::Flag => format!("--{}", Parameter.Name),
        // Control values are written `--set name=value`; `--control` stays accepted.
        Form::Repeated if Parameter.Name == "Control" => "--Set, --Control <Control>".into(),
        _ => format!("--{0} <{0}>", Parameter.Name),
    }
}
/// The arguments of a command on one line: positional arguments in order,
/// then required options, then a marker when optional ones exist.
fn Signature(Locale: &Locale, Command: &CommandSpec) -> String {
    let mut Parts: Vec<String> = Command
        .Parameters
        .iter()
        .filter(|Parameter| Positional(Parameter))
        .map(Placeholder)
        .collect();
    Parts.extend(
        Command
            .Parameters
            .iter()
            .filter(|Parameter| !Positional(Parameter) && Parameter.Required)
            .map(OptionText),
    );
    if Command
        .Parameters
        .iter()
        .any(|Parameter| !Positional(Parameter) && !Parameter.Required)
    {
        Parts.push(format!("[{}]", Locale.T(M::Options)));
    }
    Parts.join(" ")
}
/// How a command is written, for help and for a refused command line.
pub(super) fn Usage(Locale: &Locale, Command: &CommandSpec) -> String {
    let Signature = Signature(Locale, Command);
    let Path = format!("{Program} {} {}", Command.Noun, Command.Verb);
    if Signature.is_empty() {
        Path
    } else {
        format!("{Path} {Signature}")
    }
}
/// How the verbs of a noun are written.
pub(super) fn NounUsage(Locale: &Locale, Entry: &Noun) -> String {
    format!(
        "{Program} {} <{}> [{}]",
        Entry.Name,
        Locale.T(M::HelpAction),
        Locale.T(M::Options)
    )
}
/// How any command is written.
pub(super) fn RootUsage(Locale: &Locale) -> String {
    format!(
        "{Program} <{}> <{}> [{}]",
        Locale.T(M::Commands),
        Locale.T(M::HelpAction),
        Locale.T(M::Options)
    )
}
/// The help command that describes the command a line reaches.
pub(super) fn HelpCommand(Arguments: &[String]) -> String {
    match Reached(Arguments) {
        (_, Some(Command)) => format!("{Program} {} {} --Help", Command.Noun, Command.Verb),
        (Some(Entry), None) => format!("{Program} {} --Help", Entry.Name),
        (None, _) => format!("{Program} --Help"),
    }
}
/// The usage line of the command a line reaches.
pub(super) fn ReachedUsage(Locale: &Locale, Arguments: &[String]) -> String {
    match Reached(Arguments) {
        (_, Some(Command)) => Usage(Locale, Command),
        (Some(Entry), None) => NounUsage(Locale, Entry),
        (None, _) => RootUsage(Locale),
    }
}

/// Indented rows of a name and its description, the names padded to the widest.
fn Entries(Text: &mut Text, Entries: Vec<(Row, String)>) {
    let Widest = Entries
        .iter()
        .map(|(Name, _)| Width(Name))
        .fold(0, usize::max);
    for (Name, Description) in Entries {
        let mut Row = vec![Plain(Indent)];
        let Gap = Widest - Width(&Name) + Gutter;
        Row.extend(Name);
        if !Description.is_empty() {
            Row.push(Plain(" ".repeat(Gap)));
            Row.push(Plain(Description));
        }
        Text.Row(Row);
    }
}
fn UsageRow(Text: &mut Text, Locale: &Locale, Usage: String) {
    Text.Blank();
    Text.Row(vec![Dim(Locale.T(M::Usage)), Plain(Indent), Plain(Usage)]);
}
/// What a parameter accepts beyond its label: its default, and its choices
/// when they are few.
fn Description(Locale: &Locale, Parameter: &Parameter) -> String {
    let mut Text = Locale.T((Parameter.Label)());
    if let Accepts::Choice(Values) = Parameter.Accepts
        && Values.len() <= InlineChoices
    {
        Text.push_str(&format!(" [{}]", Values.join("|")));
    }
    if let Some(Value) = Parameter.Default {
        Text.push_str(&format!(" ({})", Locale.T(M::HelpDefault { Value })));
    }
    Text
}
/// Choices too many for the description, on rows of their own.
fn Choices(Text: &mut Text, Parameters: &[&Parameter]) {
    for Parameter in Parameters {
        if let Accepts::Choice(Values) = Parameter.Accepts
            && Values.len() > InlineChoices
        {
            Text.Blank();
            Text.Row(vec![Dim(Placeholder(Parameter).replace(['[', ']'], ""))]);
            Text.Row(vec![Plain(Indent), Plain(Values.join(", "))]);
        }
    }
}

fn Shortcuts() -> String {
    ShortcutRows
        .iter()
        .map(|Row| Row.0)
        .collect::<Vec<_>>()
        .join(", ")
}
pub(super) fn Root(Locale: &Locale) -> Text {
    let mut Text = Text::default();
    Text.Row(vec![
        Span("Armillary CLI", Role::Accent),
        Dim(format!(" {}", env!("CARGO_PKG_VERSION"))),
    ]);
    Text.Line(Locale.T(M::AppAbout));
    UsageRow(&mut Text, Locale, RootUsage(Locale));
    Text.Line(Locale.T(M::RootOpens));
    for Group in Group::Order {
        Text.Heading(Locale.T(Group.Label()));
        Entries(
            &mut Text,
            NounTable
                .iter()
                .filter(|Entry| Entry.Group == Group)
                .map(|Entry| (Entry.Name.to_owned(), (Entry.Label)()))
                .chain((Group == Group::Client).then(|| (Shortcuts(), M::UpdateCommand)))
                .map(|(Name, Label)| (vec![Span(Name, Role::Strong)], Locale.T(Label)))
                .collect(),
        );
    }
    Text.Heading(Locale.T(M::HelpGlobalOptions));
    Entries(
        &mut Text,
        Globals
            .iter()
            .map(|Global| {
                let Short = match Global.Short {
                    Some(Short) => format!("-{Short}, "),
                    None => "    ".into(),
                };
                let Value = if Global.Value {
                    format!(" <{}>", Global.Name)
                } else {
                    String::new()
                };
                (
                    vec![Plain(format!("{Short}--{}{Value}", Global.Name))],
                    Locale.T((Global.Label)()),
                )
            })
            .collect(),
    );
    Text.Heading(Locale.T(M::HelpExamples));
    for Line in Locale.T(M::CliExamples).lines() {
        Text.Row(vec![Plain(Indent), Plain(Line.trim())]);
    }
    Text.Summary(Locale.T(M::HelpMore {
        Command: &format!("{Program} <{}>", Locale.T(M::Commands)),
    }));
    Text
}
pub(super) fn Noun(Locale: &Locale, Entry: &Noun) -> Text {
    let mut Text = Text::default();
    Text.Row(vec![
        Span(format!("{Program} {}", Entry.Name), Role::Accent),
        Dim(format!(" — {}", Locale.T((Entry.Label)()))),
    ]);
    UsageRow(&mut Text, Locale, NounUsage(Locale, Entry));
    Text.Heading(Locale.T(M::HelpAction));
    Entries(
        &mut Text,
        Commands
            .iter()
            .filter(|Command| Command.Noun == Entry.Name)
            .map(|Command| {
                let Signature = Signature(Locale, Command);
                let mut Name = vec![Span(Command.Verb, Role::Strong)];
                if !Signature.is_empty() {
                    Name.push(Dim(format!(" {Signature}")));
                }
                (Name, Locale.T((Command.Label)()))
            })
            .collect(),
    );
    Text.Summary(Locale.T(M::HelpMore {
        Command: &format!("{Program} {} <{}>", Entry.Name, Locale.T(M::HelpAction)),
    }));
    Text
}
pub(super) fn Verb(Locale: &Locale, Command: &CommandSpec) -> Text {
    let mut Text = Text::default();
    Text.Row(vec![
        Span(
            format!("{Program} {} {}", Command.Noun, Command.Verb),
            Role::Accent,
        ),
        Dim(format!(" — {}", Locale.T((Command.Label)()))),
    ]);
    UsageRow(&mut Text, Locale, Usage(Locale, Command));
    let (Arguments, Options): (Vec<&Parameter>, Vec<&Parameter>) = Command
        .Parameters
        .iter()
        .partition(|Parameter| Positional(Parameter));
    if !Arguments.is_empty() {
        Text.Heading(Locale.T(M::HelpArguments));
        Entries(
            &mut Text,
            Arguments
                .iter()
                .map(|Parameter| {
                    (
                        vec![Plain(Placeholder(Parameter))],
                        Description(Locale, Parameter),
                    )
                })
                .collect(),
        );
    }
    if !Options.is_empty() {
        Text.Heading(Locale.T(M::Options));
        Entries(
            &mut Text,
            Options
                .iter()
                .map(|Parameter| {
                    (
                        vec![Plain(OptionText(Parameter))],
                        Description(Locale, Parameter),
                    )
                })
                .collect(),
        );
    }
    Choices(
        &mut Text,
        &Arguments.into_iter().chain(Options).collect::<Vec<_>>(),
    );
    Text.Summary(Locale.T(M::HelpGlobalHint));
    Text
}

#[cfg(test)]
mod Tests {
    use super::*;
    fn Shown(Text: &Text) -> String {
        Text.Rows
            .iter()
            .map(|Row| {
                Row.iter()
                    .map(|Span| Span.Text.as_str())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
    fn Line(Arguments: &[&str]) -> Vec<String> {
        Arguments.iter().map(|Text| Text.to_string()).collect()
    }
    #[test]
    fn HelpListsEveryNounVerbArgumentAndOptionInEachLanguage() {
        for Language in ["en", "zh-Hans", "la"] {
            let Locale = Locale::New(Language);
            let RootHelp = Shown(&Root(&Locale));
            assert!(RootHelp.contains(&Locale.T(M::RootOpens)));
            for Global in Globals {
                assert!(RootHelp.contains(&format!("--{}", Global.Name)));
            }
            for Entry in NounTable {
                assert!(
                    RootHelp.contains(&format!("  {} ", Entry.Name)),
                    "{}",
                    Entry.Name
                );
                let Help = Shown(&Noun(&Locale, Entry));
                for Command in Commands.iter().filter(|Command| Command.Noun == Entry.Name) {
                    assert!(
                        Help.contains(&format!("\n  {}", Command.Verb)),
                        "{} {}",
                        Entry.Name,
                        Command.Verb
                    );
                    let Detail = Shown(&Verb(&Locale, Command));
                    for Parameter in Command.Parameters {
                        let Written = if Positional(Parameter) {
                            Placeholder(Parameter)
                        } else {
                            OptionText(Parameter)
                        };
                        assert!(
                            Detail.contains(&format!("\n  {Written}")),
                            "{} {} {Written}",
                            Entry.Name,
                            Command.Verb
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn VerbHelpListsArgumentsInOrderAndLeavesGlobalOptionsToRootHelp() {
        let Locale = Locale::New("en");
        let Command = super::super::Commands::Find("Run", "Start").unwrap();
        let Help = Shown(&Verb(&Locale, Command));
        assert!(Help.contains("armillary run start <session> <message> [Options]"));
        let Session = Help.find("\n  <session>").unwrap();
        let Message = Help.find("\n  <message>").unwrap();
        let Detach = Help.find("\n  --detach").unwrap();
        assert!(Session < Message && Message < Detach, "{Help}");
        assert!(
            !Help.contains("--Server") && !Help.contains("--Json"),
            "{Help}"
        );
        let Decide = super::super::Commands::Find("Approval", "Decide").unwrap();
        assert!(Shown(&Verb(&Locale, Decide)).contains("[approve|deny]"));
    }
    #[test]
    fn AShortcutIsWrittenInFullWhereItBeginsTheCommand() {
        let Full = |Arguments: &[&str]| Written(Line(Arguments)).join(" ");
        assert_eq!(
            Full(&["armillary", "--Lang", "Update", "Upgrade", "--Check"]),
            "armillary --lang update client update --check"
        );
        assert_eq!(
            Full(&["armillary", "Task", "Update", "1"]),
            "armillary task update 1"
        );
    }
    #[test]
    fn TheReachedCommandIsReadPastGlobalOptionsAndStopsAtValues() {
        let Path = |Arguments: &[&str]| {
            let (Noun, Verb) = Reached(&Line(Arguments));
            (Noun.map(|Noun| Noun.Name), Verb.map(|Verb| Verb.Verb))
        };
        assert_eq!(Path(&["armillary"]), (None, None));
        assert_eq!(Path(&["armillary", "Sesion", "List"]), (None, None));
        assert_eq!(
            Path(&["armillary", "--Server", "Session", "Job", "Cancel", "s"]),
            (Some("Job"), Some("Cancel"))
        );
        assert_eq!(
            Path(&["armillary", "--Lang=en", "Session", "--Help"]),
            (Some("Session"), None)
        );
        assert_eq!(
            Path(&["armillary", "Job", "Frobnicate"]),
            (Some("Job"), None)
        );
        assert_eq!(Path(&["armillary", "--", "Job", "List"]), (None, None));
        assert!(Requested(&Line(&["armillary", "Job", "-h"])));
        assert!(!Requested(&Line(&[
            "armillary",
            "Run",
            "Start",
            "s",
            "--",
            "--Help"
        ])));
        assert_eq!(
            HelpCommand(&Line(&["armillary", "Job", "Cancel", "s"])),
            "armillary job cancel --help"
        );
        assert_eq!(
            ReachedUsage(
                &Locale::New("en"),
                &Line(&["armillary", "Job", "Cancel", "s"])
            ),
            "armillary job cancel <session> <id>"
        );
    }
}
