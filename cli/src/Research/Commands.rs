use super::*;
use crate::Locale;
use clap::{ArgMatches, Command as Cli};
#[derive(Clone, Debug)]
pub enum Action {
    Providers,
    Session(String),
    Inspect {
        session: String,
        id: String,
    },
    RetryPublish,
    PendingPublish,
    PublishConfig {
        kind: String,
        file: String,
    },
    ReadConfig {
        kind: String,
        id: String,
        revision: Option<u64>,
    },
    /// A collection described by a request file instead of evidence.
    CollectRequest(String),
    Collect {
        session: String,
        evidence: String,
        archive: String,
        revision: u64,
    },
    Retry(String),
    Pending(String),
}
impl Action {
    pub fn setSession(&mut self, session: &str) {
        match self {
            Self::Session(current)
            | Self::Retry(current)
            | Self::Pending(current)
            | Self::Inspect {
                session: current, ..
            }
            | Self::Collect {
                session: current, ..
            } => {
                *current = session.to_owned();
            }
            _ => {}
        }
    }
    pub fn session(&self) -> Option<&str> {
        match self {
            Self::Session(session)
            | Self::Retry(session)
            | Self::Pending(session)
            | Self::Inspect { session, .. }
            | Self::Collect { session, .. } => Some(session),
            _ => None,
        }
    }
}
pub fn cli(locale: &Locale) -> Cli {
    crate::App::Arguments::noun(locale, "research")
}
pub fn parse(args: &ArgMatches) -> Result<Action> {
    let (verb, arguments) = args
        .subcommand()
        .ok_or_else(|| Failure::new("argument.command", "Research command is required"))?;
    let text = |key: &str| {
        arguments
            .get_one::<String>(key)
            .expect("Required argument")
            .clone()
    };
    let number = |key: &str| {
        text(key)
            .parse::<u64>()
            .expect("The parser accepts only decimal numbers")
    };
    Ok(match verb {
        "providers" => Action::Providers,
        "session" => Action::Session(text("session")),
        "inspect" => Action::Inspect {
            session: text("session"),
            id: text("evidence"),
        },
        "collect" if arguments.contains_id("file") => Action::CollectRequest(text("file")),
        "collect" => Action::Collect {
            session: text("session"),
            evidence: text("evidence"),
            archive: text("archive"),
            revision: number("revision"),
        },
        "retry" => Action::Retry(text("session")),
        "pending" => Action::Pending(text("session")),
        _ => return Err(Failure::new("argument.command", "Unknown research command")),
    })
}
/// The pending configuration publication, or its retry.
fn parsePublication(noun: &ArgMatches) -> Result<Action> {
    match noun.subcommand_name() {
        Some("pending") => Ok(Action::PendingPublish),
        Some("retry") => Ok(Action::RetryPublish),
        Some("publish") => {
            let arguments = noun
                .subcommand_matches("publish")
                .expect("selected publish");
            Ok(Action::PublishConfig {
                kind: arguments
                    .get_one::<String>("kind")
                    .expect("required kind")
                    .clone(),
                file: arguments
                    .get_one::<String>("file")
                    .expect("required file")
                    .clone(),
            })
        }
        Some("get") => {
            let arguments = noun.subcommand_matches("get").expect("selected get");
            Ok(Action::ReadConfig {
                kind: arguments
                    .get_one::<String>("kind")
                    .expect("required kind")
                    .clone(),
                id: arguments
                    .get_one::<String>("id")
                    .expect("required ID")
                    .clone(),
                revision: arguments
                    .get_one::<String>("revision")
                    .map(|revision| {
                        revision
                            .parse::<u64>()
                            .map_err(|error| Failure::new("argument.number", error.to_string()))
                    })
                    .transpose()?,
            })
        }
        _ => Err(Failure::new(
            "argument.command",
            "Unknown publication command",
        )),
    }
}
/// Terminal commands use the CLI grammar; `.` explicitly selects the current Session.
pub fn terminalAction(
    text: &str,
    current: Option<&str>,
    locale: &Locale,
) -> Result<Option<Action>> {
    let noun = match text.split_whitespace().next() {
        Some("/research") => "research",
        Some("/config") => "config",
        _ => return Ok(None),
    };
    let invalid = |_| {
        Failure::new(
            "research.command",
            "Invalid research command; inspect the research help",
        )
    };
    let mut args = words(text)?;
    args[0] = noun.into();
    if noun == "config" {
        let matches = crate::App::Arguments::noun(locale, noun)
            .try_get_matches_from(args)
            .map_err(invalid)?;
        return parsePublication(&matches).map(Some);
    }
    if args.len() == 1 {
        args.push("providers".into());
    }
    if matches!(
        args.get(1).map(String::as_str),
        Some("session" | "inspect" | "collect" | "pending" | "retry")
    ) && args.get(2).map(String::as_str) == Some(".")
    {
        args[2] = current
            .ok_or_else(|| Failure::new("argument.session", "Select a Session"))?
            .into();
    }
    let matches = cli(locale).try_get_matches_from(args).map_err(invalid)?;
    parse(&matches).map(Some)
}
fn words(text: &str) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut escaped = false;
    let mut started = false;
    for character in text.chars() {
        if escaped {
            word.push(character);
            escaped = false;
            started = true;
            continue;
        }
        if character == '\\' && quote != Some('\'') {
            escaped = true;
            started = true;
            continue;
        }
        if let Some(delimiter) = quote {
            if character == delimiter {
                quote = None;
            } else {
                word.push(character);
            }
            continue;
        }
        if matches!(character, '\'' | '"') {
            quote = Some(character);
            started = true;
        } else if character.is_whitespace() {
            if started {
                out.push(std::mem::take(&mut word));
                started = false;
            }
        } else {
            word.push(character);
            started = true;
        }
    }
    if quote.is_some() || escaped {
        return Err(Failure::new(
            "research.command",
            "Unterminated quoted argument",
        ));
    }
    if started {
        out.push(word);
    }
    Ok(out)
}
