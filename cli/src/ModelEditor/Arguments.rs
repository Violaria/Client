use super::*;
use clap::{ArgMatches, Command as Cli};
pub fn Cli(Locale: &Locale) -> Cli {
    crate::App::Arguments::Noun(Locale, "Draft")
}
pub fn Parse(Noun: &ArgMatches) -> Result<Action> {
    let (Verb, Arguments) = Noun.subcommand().ok_or_else(|| Fail("Input"))?;
    let Text = |Key: &str| {
        Arguments
            .get_one::<String>(Key)
            .cloned()
            .ok_or_else(|| Fail("Input"))
    };
    let Number = |Key: &str| Text(Key)?.parse::<u64>().map_err(|_| Fail("Input"));
    let Draft = match Verb {
        "Begin" => DraftAction::Begin {
            Kind: Text("Kind")?,
            Id: Text("Id")?,
            Revision: Number("Revision")?,
        },
        "Import" => DraftAction::Import {
            Kind: Text("Kind")?,
            File: Text("File")?,
        },
        "Set" => DraftAction::Set {
            Pointer: Text("Pointer")?,
            Value: serde_json::from_str(&Text("JsonValue")?).map_err(|_| Fail("Input"))?,
        },
        "Remove" => DraftAction::Remove(Text("Pointer")?),
        "Pin" => DraftAction::Pin(Text("Revision")?),
        "Export" => DraftAction::Export(Text("File")?),
        "Get" => DraftAction::Show,
        "Catalog" => DraftAction::Catalog,
        "Validate" => DraftAction::Validate,
        "Publish" => DraftAction::Publish,
        "Retry" => DraftAction::Retry,
        "Discard" => DraftAction::Discard,
        _ => return Err(Fail("Input")),
    };
    Ok(Action::Draft(Draft))
}
/// TUI's final argument is literal text, not shell syntax. JSON and spaced paths survive.
pub fn Terminal(Text: &str, Locale: &Locale) -> Result<Action> {
    let Tail = Text
        .strip_prefix("/draft")
        .filter(|Remainder| Remainder.is_empty() || Remainder.starts_with(char::is_whitespace))
        .ok_or_else(|| Fail("Input"))?
        .trim();
    // A command of one word is an operation without arguments.
    let (Operation, Rest) = Tail.split_once(char::is_whitespace).unwrap_or((Tail, ""));
    let mut Args = vec!["Draft", Operation];
    let Rest = Rest.trim();
    if Operation == "Set" {
        let (Pointer, Json) = Rest
            .split_once(char::is_whitespace)
            .ok_or_else(|| Fail("Input"))?;
        Args.extend([Pointer, Json.trim()]);
    } else if Operation == "Import" {
        let (Kind, Rest) = Rest
            .split_once(char::is_whitespace)
            .ok_or_else(|| Fail("Input"))?;
        let File = Rest
            .trim_start()
            .strip_prefix("--File ")
            .filter(|File| !File.trim().is_empty())
            .ok_or_else(|| Fail("Input"))?;
        Args.extend([Kind, "--File", File.trim()]);
    } else if Operation == "Export" {
        let File = Rest
            .strip_prefix("--File ")
            .filter(|File| !File.trim().is_empty())
            .ok_or_else(|| Fail("Input"))?;
        Args.extend(["--File", File.trim()]);
    } else {
        Args.extend(Rest.split_whitespace());
    }
    let Noun = Cli(Locale)
        .try_get_matches_from(Args)
        .map_err(|_| Fail("Input"))?;
    Parse(&Noun)
}
