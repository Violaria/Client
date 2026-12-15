//! Canonical spelling and operations shared by clients with a slash prompt.
use ArmillaryClientCore::Transport::{Failure, Result};
use ArmillaryProtocol::{
    ApprovalMode, InputPriority, SessionCreate, SessionCronRequest, SessionMessageMode,
};
use serde_json::json;
/// The terminal's commands that are not nouns and take words of their own.
const TerminalCommands: &[(&str, &[&str])] = &[
    ("/approve", &["All", "Auto", "Ask", "Plan"]),
    ("/buddy", &["Card", "Hatch", "Mute", "Pet", "Unmute"]),
    ("/credential", &["Get", "Set"]),
    ("/ide", &["Install", "Open"]),
    ("/instructions", &["Append", "Clear", "Replace"]),
    ("/language", &["Set"]),
    ("/mcp", &["List", "Probe"]),
    ("/messages", &["Hold", "Off", "Wake"]),
    ("/permissions", &["Remove"]),
    (
        "/plugin",
        &[
            "Disable",
            "Enable",
            "Install",
            "List",
            "Uninstall",
            "Update",
            "Validate",
        ],
    ),
    ("/proactive", &["Stop"]),
    ("/resolve", &["Unknown", "Applied", "NotApplied"]),
    ("/statusline", &["Off"]),
    ("/vim", &["On", "Off"]),
    ("/workbench", &["Split"]),
    ("/workflows", &["Activity", "Reconcile", "Resume", "Signal"]),
];
/// Words the terminal adds to the verbs of a noun.
const TerminalVerbs: &[&str] = &[
    "Catalog", "Catalogs", "Collect", "Context", "Discard", "Export", "Get", "Health", "Leave",
    "List", "Pending", "Probe", "Publish", "Retry", "Roster", "Select", "Status", "Usage", "Use",
];

/// Whether two spellings name the same thing: capitals, hyphens and
/// underscores aside.
pub fn Same(Left: &str, Right: &str) -> bool {
    let Letters = |Text: &str| -> Vec<char> {
        Text.chars()
            .filter(|Letter| !matches!(Letter, '-' | '_'))
            .flat_map(char::to_lowercase)
            .collect()
    };
    Letters(Left) == Letters(Right)
}
/// A slash command of the terminal, its name in lower case and the verb that
/// follows as the tables declare it. A name the terminal does not know is left
/// as written.
pub fn Canonical(
    Text: &str,
    Noun: fn(&str) -> Option<&'static str>,
    Verb: fn(&str, &str) -> Option<&'static str>,
    Option: fn(&str) -> Option<String>,
) -> String {
    let Split = |Text: &str| -> (String, String) {
        let At = match Text.find(char::is_whitespace) {
            Some(Explicit) => Explicit,
            // A final word ends at the end of the input.
            None => Text.len(),
        };
        (Text[..At].to_owned(), Text[At..].to_owned())
    };
    let (Head, Rest) = Split(Text);
    let Space = Rest.len() - Rest.trim_start().len();
    let (Word, Tail) = Split(&Rest[Space..]);
    let Lower = Head.to_lowercase();
    let Own = TerminalCommands.iter().find(|(Name, _)| *Name == Lower);
    let Named = Lower.strip_prefix('/').and_then(Noun);
    let Second = match (Own, Named) {
        (Some((_, Accepted)), _) => Accepted.iter().copied().find(|Name| Same(Name, &Word)),
        (None, Some(Name)) => Verb(Name, &Word)
            .or_else(|| TerminalVerbs.iter().copied().find(|Verb| Same(Verb, &Word))),
        (None, None) => return Text.to_owned(),
    };
    let Word = Second.map_or(Word, str::to_owned);
    // The side a pane is split on, and the options of the nouns whose text is
    // parsed as a command line.
    let Tail = if Lower == "/workbench" {
        match Tail.trim() {
            Side if Same(Side, "Right") => " Right".into(),
            Side if Same(Side, "Down") => " Down".into(),
            _ => Tail,
        }
    } else if matches!(
        Lower.as_str(),
        "/research" | "/candidate" | "/draft" | "/gateway" | "/session" | "/worktree"
    ) {
        Tail.split_inclusive(char::is_whitespace)
            .map(|Piece| {
                let Bare = Piece.trim_end();
                match Bare.strip_prefix("--").and_then(Option) {
                    Some(Declared) => format!("{Declared}{}", &Piece[Bare.len()..]),
                    None => Piece.to_owned(),
                }
            })
            .collect()
    } else {
        Tail
    };
    format!("{Lower}{}{Word}{Tail}", &Rest[..Space])
}
pub fn Remainder<'a>(Text: &'a str, Words: &[&str]) -> &'a str {
    // The caller has matched these words already; text without them has no remainder.
    Words
        .iter()
        .fold(Text, |Rest, Word| {
            Rest.trim_start()
                .strip_prefix(Word)
                .expect("word was split from this command")
        })
        .trim_start()
}
pub fn Priority(Text: &str) -> Result<InputPriority> {
    let Declared = ["Now", "Next", "Later"]
        .into_iter()
        .find(|Name| Name.eq_ignore_ascii_case(Text))
        .unwrap_or(Text);
    serde_json::from_value(json!(Declared))
        .map_err(|_| Failure::New("Input.Priority", "Expected now, next or later"))
}

pub enum Op<'a> {
    Help,
    Hooks,
    CopyArgs(&'a [&'a str]),
    Stats,
    ReleaseNotes,
    Status,
    ThinkBack,
    VimArgs(&'a [&'a str]),
    ColorArgs(&'a [&'a str]),
    Statusline,
    Keybindings,
    Export,
    Workflows,
    WorkflowsArgs(&'a [&'a str]),
    Exit,
    Settings,
    Set(String, String),
    PermissionsArgs(&'a [&'a str]),
    ResolveArgs(&'a [&'a str]),
    Approve(Option<ApprovalMode>),
    Messages(Option<SessionMessageMode>),
    Instructions(Option<crate::Settings::Instructions>),
    Autocompact,
    AutocompactValue(&'a str),
    Attach,
    AttachPath(String),
    Detach,
    LanguageArgs(&'a [&'a str]),
    LocationArgs(&'a [&'a str]),
    ColorModeArgs(&'a [&'a str]),
    Skill,
    Capability,
    Theme,
    Menu,
    JobArgs(&'a [&'a str]),
    WorktreeArgs(&'a [&'a str]),
    WorkflowArgs(&'a [&'a str]),
    CronArgs(&'a [&'a str]),
    Session(SessionAction<'a>),
    Unmatched,
}

pub enum SessionAction<'a> {
    SessionList,
    Context,
    Select(&'a str),
    Create,
    Start(Box<SessionCreate>),
    Lifecycle(&'a str),
    Close,
    Cancel,
    Retry,
    Inputs,
    Queue(InputPriority, Option<String>),
    Withdraw(&'a str),
    Split(crate::Workbench::Split::Direction),
    Fork(String),
    Rename(Option<String>),
    Tag(Vec<String>),
    Proactive(SessionCronRequest),
    Stop(&'a str),
    Schedules,
}

pub fn Parse<'a>(
    Text: &str,
    Args: &'a [&'a str],
    Mode: Option<ApprovalMode>,
    Anonymous: Option<bool>,
) -> Result<Op<'a>> {
    Ok(match Args {
        ["/help"] => Op::Help,
        ["/hooks"] => Op::Hooks,
        ["/copy", Words @ ..] => Op::CopyArgs(Words),
        ["/stats"] => Op::Stats,
        ["/release-notes"] => Op::ReleaseNotes,
        ["/status"] => Op::Status,
        ["/think-back" | "/thinkback-play"] => Op::ThinkBack,
        ["/vim", Words @ ..] => Op::VimArgs(Words),
        ["/color", Words @ ..] => Op::ColorArgs(Words),
        ["/statusline", ..] => Op::Statusline,
        ["/keybindings"] => Op::Keybindings,
        ["/export", ..] => Op::Export,
        ["/workflows"] => Op::Workflows,
        ["/workflows", Args @ ..] => Op::WorkflowsArgs(Args),
        ["/exit"] => Op::Exit,
        ["/settings"] => Op::Settings,
        ["/set"] => Op::Settings,
        ["/set", Name, ..] => Op::Set((*Name).into(), Remainder(Text, &["/set", Name]).into()),
        ["/permissions", Words @ ..] => Op::PermissionsArgs(Words),
        ["/resolve", Words @ ..] => Op::ResolveArgs(Words),
        ["/plan"] | ["/approve", "Plan"] => Op::Approve(Some(ApprovalMode::Plan)),
        ["/approve", Words @ ..] => Op::Approve(match Words {
            ["All"] => Some(ApprovalMode::ApproveAll),
            ["Auto"] => Some(ApprovalMode::Auto),
            ["Ask"] => Some(ApprovalMode::Ask),
            _ => None,
        }),
        ["/messages", Words @ ..] => Op::Messages(match Words {
            ["Wake"] => Some(SessionMessageMode::Wake),
            ["Hold"] => Some(SessionMessageMode::Hold),
            ["Off"] => Some(SessionMessageMode::Off),
            _ => None,
        }),
        ["/instructions", ..] => Op::Instructions(crate::Settings::Instructions::Parse(Remainder(
            Text,
            &["/instructions"],
        ))),
        ["/autocompact"] => Op::Autocompact,
        ["/autocompact", Value] => Op::AutocompactValue(Value),
        ["/attach"] => Op::Attach,
        ["/attach", ..] => Op::AttachPath(Remainder(Text, &["/attach"]).into()),
        ["/detach"] => Op::Detach,
        ["/language", Words @ ..] => Op::LanguageArgs(Words),
        ["/location", Words @ ..] => Op::LocationArgs(Words),
        ["/color-mode", Words @ ..] => Op::ColorModeArgs(Words),
        ["/skill", "List"] => Op::Skill,
        ["/capability", "List"] => Op::Capability,
        ["/theme"] => Op::Theme,
        ["/menu"] => Op::Menu,
        ["/job", Rest @ ..] => Op::JobArgs(Rest),
        ["/worktree", Rest @ ..] => Op::WorktreeArgs(Rest),
        ["/workflow", Rest @ ..] => Op::WorkflowArgs(Rest),
        ["/cron", Rest @ ..] => Op::CronArgs(Rest),
        [
            "/session" | "/input" | "/run" | "/workbench" | "/rename" | "/tag" | "/fork",
            ..,
        ]
        | ["/assistant"]
        | ["/assistant", _]
        | ["/proactive"]
        | ["/proactive", _, _, ..] => Op::Session(SessionCommand(Text, Args, Mode, Anonymous)?),
        ["/theme" | "/skill" | "/capability" | "/help" | "/exit", ..] => return Err(Invalid()),
        _ => Op::Unmatched,
    })
}
fn SessionCommand<'a>(
    Text: &str,
    Args: &'a [&'a str],
    Mode: Option<ApprovalMode>,
    Anonymous: Option<bool>,
) -> Result<SessionAction<'a>> {
    use crate::Workbench::Split::Direction;
    Ok(match Args {
        ["/assistant"] | ["/session", "List"] => SessionAction::SessionList,
        ["/assistant", Id] | ["/session", "Select", Id] => SessionAction::Select(Id),
        ["/session", "Context"] => SessionAction::Context,
        ["/session", "Create"] => SessionAction::Create,
        ["/session", "Create", Recipe, Workspace, Tail @ ..] => {
            let (Revision, Worktree) = match Tail {
                ["--Worktree", Name @ ..] if Name.len() <= 1 => (
                    None,
                    Some(ArmillaryProtocol::SessionWorktreeRequest {
                        Name: Name.first().map(|Name| (*Name).to_owned()),
                    }),
                ),
                [] => (None, None),
                [Revision] => (
                    Some(
                        Revision
                            .parse::<u64>()
                            .map_err(|_| Failure::New("Terminal.Command", "Invalid revision"))?,
                    ),
                    None,
                ),
                _ => return Err(Invalid()),
            };
            SessionAction::Start(Box::new(SessionCreate {
                Recipe: ArmillaryProtocol::RecipeSelection {
                    Id: (*Recipe).into(),
                    Revision,
                },
                WorkspaceId: (*Workspace).into(),
                Model: None,
                Controls: None,
                Worktree,
                ApprovalMode: Mode,
                Anonymous,
            }))
        }
        ["/session", Action @ ("Pause" | "Resume")] => SessionAction::Lifecycle(Action),
        ["/session", "Close"] => SessionAction::Close,
        ["/input", "List"] => SessionAction::Inputs,
        ["/input", "Send", Timing, _, ..] => SessionAction::Queue(
            Priority(Timing)?,
            Some(Remainder(Text, &["/input", "Send", Timing]).into()),
        ),
        ["/input", "Retry"] => SessionAction::Queue(InputPriority::Next, None),
        ["/input", "Withdraw", Id] => SessionAction::Withdraw(Id),
        ["/run", "Cancel"] => SessionAction::Cancel,
        ["/run", "Retry"] => SessionAction::Retry,
        ["/run", ..] => return Err(Failure::New("Terminal.Command", "Invalid run command")),
        ["/workbench", "Split", "Right"] => SessionAction::Split(Direction::Horizontal),
        ["/workbench", "Split", "Down"] => SessionAction::Split(Direction::Vertical),
        ["/rename", ..] => {
            let Name = Remainder(Text, &["/rename"]);
            SessionAction::Rename((!Name.is_empty()).then(|| Name.to_owned()))
        }
        ["/tag", Tags @ ..] => SessionAction::Tag(
            Tags.iter()
                .map(|Tag| Tag.trim_start_matches('#').to_owned())
                .collect(),
        ),
        ["/fork", ..] => SessionAction::Fork(Remainder(Text, &["/fork"]).into()),
        ["/proactive"] => SessionAction::Schedules,
        ["/proactive", "Stop", Id] => SessionAction::Stop(Id),
        ["/proactive", Interval, _, ..] => {
            let Minutes = Interval
                .strip_suffix('m')
                .and_then(|S| S.parse::<u64>().ok())
                .filter(|N| *N > 0 && *N <= 60 && 60 % N == 0)
                .ok_or_else(|| {
                    Failure::New(
                        "Argument.Interval",
                        "Use a minute interval that divides an hour, such as 5m",
                    )
                })?;
            let Cron = if Minutes == 60 {
                "0 * * * *".to_string()
            } else {
                format!("*/{Minutes} * * * *")
            };
            let Request = ArmillaryProtocol::SessionCronRequest {
                Cron,
                Prompt: Remainder(Text, &["/proactive", Interval]).into(),
                Timezone: "UTC".into(),
                Recurring: Some(true),
                Durable: Some(false),
                Fold: None,
                ExpiresAtUnixMs: None,
                Skill: None,
            };

            SessionAction::Proactive(Request)
        }
        _ => return Err(Invalid()),
    })
}
fn Invalid() -> Failure {
    Failure::New("Terminal.Command", "Invalid terminal command")
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn CommandsPreserveFreeTextAndSettings() {
        let Text = "/attach project notes/read me";
        assert!(
            matches!(Parse(Text,&Text.split_whitespace().collect::<Vec<_>>(),None,None).unwrap(),Op::AttachPath(Path) if Path=="project notes/read me")
        );
        let Text = "/input Send Next Keep  this\nline";
        assert!(
            matches!(Parse(Text,&Text.split_whitespace().collect::<Vec<_>>(),None,None).unwrap(),Op::Session(SessionAction::Queue(InputPriority::Next,Some(Input))) if Input=="Keep  this\nline")
        );
        let Text = "/session Create work files --Worktree branch";
        let Op::Session(SessionAction::Start(Request)) = Parse(
            Text,
            &Text.split_whitespace().collect::<Vec<_>>(),
            Some(ApprovalMode::Plan),
            Some(true),
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(Request.ApprovalMode, Some(ApprovalMode::Plan));
        assert_eq!(Request.Anonymous, Some(true));
        assert_eq!(Request.Worktree.unwrap().Name.as_deref(), Some("branch"));
    }
}
