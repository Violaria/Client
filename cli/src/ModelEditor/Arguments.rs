use super::*;
use clap::{ArgMatches, Command as Cli};
pub fn cli(locale: &Locale) -> Cli {
    crate::App::Arguments::noun(locale, "draft")
}
pub fn parse(noun: &ArgMatches) -> Result<Action> {
    let (verb, arguments) = noun.subcommand().ok_or_else(|| fail("input"))?;
    let text = |key: &str| {
        arguments
            .get_one::<String>(key)
            .cloned()
            .ok_or_else(|| fail("input"))
    };
    let number = |key: &str| text(key)?.parse::<u64>().map_err(|_| fail("input"));
    let draft = match verb {
        "begin" => DraftAction::Begin {
            kind: text("kind")?,
            id: text("id")?,
            revision: number("revision")?,
        },
        "import" => DraftAction::Import {
            kind: text("kind")?,
            file: text("file")?,
        },
        "set" => DraftAction::Set {
            pointer: text("pointer")?,
            value: serde_json::from_str(&text("jsonValue")?).map_err(|_| fail("input"))?,
        },
        "remove" => DraftAction::Remove(text("pointer")?),
        "pin" => DraftAction::Pin(text("revision")?),
        "export" => DraftAction::Export(text("file")?),
        "get" => DraftAction::Show,
        "catalog" => DraftAction::Catalog,
        "validate" => DraftAction::Validate,
        "publish" => DraftAction::Publish,
        "retry" => DraftAction::Retry,
        "discard" => DraftAction::Discard,
        _ => return Err(fail("input")),
    };
    Ok(Action::Draft(draft))
}
/// TUI's final argument is literal text, not shell syntax. JSON and spaced paths survive.
pub fn terminal(text: &str, locale: &Locale) -> Result<Action> {
    let tail = text
        .strip_prefix("/draft")
        .filter(|remainder| remainder.is_empty() || remainder.starts_with(char::is_whitespace))
        .ok_or_else(|| fail("input"))?
        .trim();
    // A command of one word is an operation without arguments.
    let (operation, rest) = tail.split_once(char::is_whitespace).unwrap_or((tail, ""));
    let mut args = vec!["draft", operation];
    let rest = rest.trim();
    if operation == "set" {
        let (pointer, json) = rest
            .split_once(char::is_whitespace)
            .ok_or_else(|| fail("input"))?;
        args.extend([pointer, json.trim()]);
    } else if operation == "import" {
        let (kind, rest) = rest
            .split_once(char::is_whitespace)
            .ok_or_else(|| fail("input"))?;
        let file = rest
            .trim_start()
            .strip_prefix("--file ")
            .filter(|file| !file.trim().is_empty())
            .ok_or_else(|| fail("input"))?;
        args.extend([kind, "--file", file.trim()]);
    } else if operation == "export" {
        let file = rest
            .strip_prefix("--file ")
            .filter(|file| !file.trim().is_empty())
            .ok_or_else(|| fail("input"))?;
        args.extend(["--file", file.trim()]);
    } else {
        args.extend(rest.split_whitespace());
    }
    let noun = cli(locale)
        .try_get_matches_from(args)
        .map_err(|_| fail("input"))?;
    parse(&noun)
}
