//! Reads commands however their capitals are typed: a command line and the
//! terminal's slash commands are rewritten to the names the tables declare.
use super::{
    Arguments::Globals,
    Commands::{Commands, NounTable},
    Help::Words,
};

pub(super) use ArmillaryClientOrchestration::Slash::Same;
/// How a declared name is shown: in lower case, its words joined by hyphens.
pub(crate) fn Shown(Name: &str) -> String {
    let mut Text = String::new();
    let mut Joined = false;
    for Letter in Name.chars() {
        if Letter.is_uppercase() && Joined {
            Text.push('-');
        }
        Joined = Letter.is_lowercase() || Letter.is_ascii_digit();
        Text.extend(Letter.to_lowercase());
    }
    Text
}
/// A message of the parser, its options and placeholders as help shows them.
pub(super) fn Message(Text: &str) -> String {
    let mut Written = String::new();
    let mut Rest = Text;
    while let Some(At) = ["--", "<"].iter().filter_map(|Mark| Rest.find(Mark)).min() {
        let Start = At + if Rest[At..].starts_with("--") { 2 } else { 1 };
        let Length = match Rest[Start..].find(|Letter: char| !Letter.is_ascii_alphanumeric()) {
            Some(Explicit) => Explicit,
            // A final word ends at the end of the input.
            None => Rest.len() - Start,
        };
        Written.push_str(&Rest[..Start]);
        Written.push_str(&Shown(&Rest[Start..Start + Length]));
        Rest = &Rest[Start + Length..];
    }
    Written + Rest
}
fn Noun(Word: &str) -> Option<&'static str> {
    NounTable
        .iter()
        .map(|Entry| Entry.Name)
        .find(|Name| Same(Name, Word))
}
fn Verb(Noun: &str, Word: &str) -> Option<&'static str> {
    Commands
        .iter()
        .filter(|Command| Command.Noun == Noun)
        .map(|Command| Command.Verb)
        .find(|Verb| Same(Verb, Word))
}
/// A long option as declared; `Text` is what follows its two hyphens.
fn Option(Text: &str) -> Option<String> {
    let (Word, Value) = match Text.split_once('=') {
        Some((Word, Value)) => (Word, Some(Value)),
        None => (Text, None),
    };
    let Name = Globals
        .iter()
        .map(|Global| Global.Name)
        .chain(
            Commands
                .iter()
                .flat_map(|Command| Command.Parameters.iter().map(|Parameter| Parameter.Name)),
        )
        .chain(["Set"])
        .find(|Name| Same(Name, Word))?;
    Some(match Value {
        Some(Value) => format!("--{Name}={Value}"),
        None => format!("--{Name}"),
    })
}
/// A command line in the declared names. Arguments after `--` are values, as
/// is what no table declares.
pub(super) fn Line(mut Arguments: Vec<String>) -> Vec<String> {
    for Argument in Arguments
        .iter_mut()
        .skip(1)
        .take_while(|Argument| *Argument != "--")
    {
        if let Some(Declared) = Argument.strip_prefix("--").and_then(Option) {
            *Argument = Declared;
        }
    }
    let mut Positions = Words(&Arguments).take(2).collect::<Vec<_>>().into_iter();
    if let Some(First) = Positions.next()
        && let Some(Noun) = Noun(&Arguments[First])
    {
        Arguments[First] = Noun.to_owned();
        if let Some(Second) = Positions.next()
            && let Some(Verb) = Verb(Noun, &Arguments[Second])
        {
            Arguments[Second] = Verb.to_owned();
        }
    }
    Arguments
}
pub(crate) fn Slash(Text: &str) -> String {
    ArmillaryClientOrchestration::Slash::Canonical(Text, Noun, Verb, Option)
}
#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn CapitalsAreRead() {
        let Args = |Text: &str| Text.split(' ').map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(
            Line(Args(
                "armillary --json job cancel --keyFile=x work -- --json"
            )),
            Args("armillary --Json Job Cancel --KeyFile=x work -- --json")
        );
        for (Typed, Declared) in [
            ("/Session list", "/session List"),
            ("/rename list", "/rename list"),
            ("/workbench split right", "/workbench Split Right"),
            ("/agent start {\"a\": 1}", "/agent Start {\"a\": 1}"),
            ("/review list", "/review list"),
        ] {
            assert_eq!(Slash(Typed), Declared);
        }
    }
    #[test]
    fn NamesAreShownInLowerCase() {
        assert_eq!(Shown("KeyFile"), "key-file");
        assert_eq!(Shown("List"), "list");
        assert_eq!(
            Message("the argument '--KeyFile <KeyFile>' cannot be used with '--Server <Server>'"),
            "the argument '--key-file <key-file>' cannot be used with '--server <server>'"
        );
    }
}
