use super::*;
use crate::Locale;
use clap::{ArgMatches, Command as Cli};
#[derive(Clone, Debug)]
pub enum Action {
    Providers,
    Session(String),
    Inspect {
        Session: String,
        Id: String,
    },
    RetryPublish,
    PendingPublish,
    PublishConfig {
        Kind: String,
        File: String,
    },
    ReadConfig {
        Kind: String,
        Id: String,
        Revision: Option<u64>,
    },
    /// A collection described by a request file instead of evidence.
    CollectRequest(String),
    Collect {
        Session: String,
        Evidence: String,
        Archive: String,
        Revision: u64,
    },
    Retry(String),
    Pending(String),
}
impl Action {
    pub fn SetSession(&mut self, Session: &str) {
        match self {
            Self::Session(Current)
            | Self::Retry(Current)
            | Self::Pending(Current)
            | Self::Inspect {
                Session: Current, ..
            }
            | Self::Collect {
                Session: Current, ..
            } => {
                *Current = Session.to_owned();
            }
            _ => {}
        }
    }
    pub fn SessionArgument(&self) -> Option<&str> {
        match self {
            Self::Session(Session)
            | Self::Retry(Session)
            | Self::Pending(Session)
            | Self::Inspect { Session, .. }
            | Self::Collect { Session, .. } => Some(Session),
            _ => None,
        }
    }
}
pub fn Cli(Locale: &Locale) -> Cli {
    crate::App::Arguments::Noun(Locale, "Research")
}
pub fn Parse(Args: &ArgMatches) -> Result<Action> {
    let (Verb, Arguments) = Args
        .subcommand()
        .ok_or_else(|| Failure::New("Argument.Command", "Research command is required"))?;
    let Text = |Key: &str| {
        Arguments
            .get_one::<String>(Key)
            .expect("Required argument")
            .clone()
    };
    let Number = |Key: &str| {
        Text(Key)
            .parse::<u64>()
            .expect("The parser accepts only decimal numbers")
    };
    Ok(match Verb {
        "Providers" => Action::Providers,
        "Session" => Action::Session(Text("Session")),
        "Inspect" => Action::Inspect {
            Session: Text("Session"),
            Id: Text("Evidence"),
        },
        "Collect" if Arguments.contains_id("File") => Action::CollectRequest(Text("File")),
        "Collect" => Action::Collect {
            Session: Text("Session"),
            Evidence: Text("Evidence"),
            Archive: Text("Archive"),
            Revision: Number("Revision"),
        },
        "Retry" => Action::Retry(Text("Session")),
        "Pending" => Action::Pending(Text("Session")),
        _ => return Err(Failure::New("Argument.Command", "Unknown research command")),
    })
}
/// The pending configuration publication, or its retry.
fn ParsePublication(Noun: &ArgMatches) -> Result<Action> {
    match Noun.subcommand_name() {
        Some("Pending") => Ok(Action::PendingPublish),
        Some("Retry") => Ok(Action::RetryPublish),
        Some("Publish") => {
            let Arguments = Noun
                .subcommand_matches("Publish")
                .expect("selected publish");
            Ok(Action::PublishConfig {
                Kind: Arguments
                    .get_one::<String>("Kind")
                    .expect("required kind")
                    .clone(),
                File: Arguments
                    .get_one::<String>("File")
                    .expect("required file")
                    .clone(),
            })
        }
        Some("Get") => {
            let Arguments = Noun.subcommand_matches("Get").expect("selected get");
            Ok(Action::ReadConfig {
                Kind: Arguments
                    .get_one::<String>("Kind")
                    .expect("required kind")
                    .clone(),
                Id: Arguments
                    .get_one::<String>("Id")
                    .expect("required ID")
                    .clone(),
                Revision: Arguments
                    .get_one::<String>("Revision")
                    .map(|Revision| {
                        Revision
                            .parse::<u64>()
                            .map_err(|Error| Failure::New("Argument.Number", Error.to_string()))
                    })
                    .transpose()?,
            })
        }
        _ => Err(Failure::New(
            "Argument.Command",
            "Unknown publication command",
        )),
    }
}
/// Terminal commands use the CLI grammar; `.` explicitly selects the current Session.
pub fn TerminalAction(
    Text: &str,
    Current: Option<&str>,
    Locale: &Locale,
) -> Result<Option<Action>> {
    let Noun = match Text.split_whitespace().next() {
        Some("/research") => "Research",
        Some("/config") => "Config",
        _ => return Ok(None),
    };
    let Invalid = |_| {
        Failure::New(
            "Research.Command",
            "Invalid research command; inspect the research help",
        )
    };
    let mut Args = Words(Text)?;
    Args[0] = Noun.into();
    if Noun == "Config" {
        let Matches = crate::App::Arguments::Noun(Locale, Noun)
            .try_get_matches_from(Args)
            .map_err(Invalid)?;
        return ParsePublication(&Matches).map(Some);
    }
    if Args.len() == 1 {
        Args.push("Providers".into());
    }
    if matches!(
        Args.get(1).map(String::as_str),
        Some("Session" | "Inspect" | "Collect" | "Pending" | "Retry")
    ) && Args.get(2).map(String::as_str) == Some(".")
    {
        Args[2] = Current
            .ok_or_else(|| Failure::New("Argument.Session", "Select a Session"))?
            .into();
    }
    let Matches = Cli(Locale).try_get_matches_from(Args).map_err(Invalid)?;
    Parse(&Matches).map(Some)
}
fn Words(Text: &str) -> Result<Vec<String>> {
    let mut Out = Vec::new();
    let mut Word = String::new();
    let mut Quote = None;
    let mut Escaped = false;
    let mut Started = false;
    for Character in Text.chars() {
        if Escaped {
            Word.push(Character);
            Escaped = false;
            Started = true;
            continue;
        }
        if Character == '\\' && Quote != Some('\'') {
            Escaped = true;
            Started = true;
            continue;
        }
        if let Some(Delimiter) = Quote {
            if Character == Delimiter {
                Quote = None;
            } else {
                Word.push(Character);
            }
            continue;
        }
        if matches!(Character, '\'' | '"') {
            Quote = Some(Character);
            Started = true;
        } else if Character.is_whitespace() {
            if Started {
                Out.push(std::mem::take(&mut Word));
                Started = false;
            }
        } else {
            Word.push(Character);
            Started = true;
        }
    }
    if Quote.is_some() || Escaped {
        return Err(Failure::New(
            "Research.Command",
            "Unterminated quoted argument",
        ));
    }
    if Started {
        Out.push(Word);
    }
    Ok(Out)
}
