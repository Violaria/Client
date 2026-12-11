//! This client itself: its installation, its connection and the failures it recorded.
use super::{Commands::ClientOperation, Completion, State::StateHome, Update};
use crate::{
    Locale,
    Messages::Message as M,
    Output,
    Ports::ClientPort,
    Present::{Dim, Plain, Role, Span, Text},
    Transport::{Failure, Result},
    UsageStatistics::{self, Statistics},
};
use clap::ArgMatches;
use serde_json::{Value, json};
use std::{
    io::IsTerminal,
    path::{Path, PathBuf},
};

/// What changed in each release, newest first.
pub(crate) const ReleaseNotes: &str = include_str!("../../../RELEASE-NOTES.md");
/// The time between two lines of the review.
const ReviewPace: std::time::Duration = std::time::Duration::from_millis(300);
/// Failures kept.
const KeptFailures: usize = 200;

fn Fault(Error: impl std::fmt::Display) -> Failure {
    Failure::New("File.State", Error.to_string())
}

pub(super) async fn Execute(
    Operation: ClientOperation,
    Arguments: &ArgMatches,
    Locale: &Locale,
    Server: &str,
    KeyFile: &Path,
    JsonMode: bool,
) -> Result<()> {
    match Operation {
        ClientOperation::Completion => {
            Output::Text(Completion::Script(super::Arguments::Value(
                Arguments, "Shell",
            )?));
            Ok(())
        }
        ClientOperation::Statistics => {
            let Days = super::Arguments::Value(Arguments, "Days")?;
            let Span = Days
                .parse::<u64>()
                .ok()
                .and_then(|Days| Days.checked_mul(UsageStatistics::DayMilliseconds))
                .ok_or_else(|| Failure::New("Argument.Days", Days))?;
            let Now = UsageStatistics::Now();
            let From = Now.saturating_sub(Span);
            let Found = Gathered(Server, KeyFile, (From, Now)).await?;
            if JsonMode {
                Output::Line(json!(Found));
            } else {
                Output::Show(&Found.Text(Locale));
            }
            Ok(())
        }
        ClientOperation::Review => {
            let Year = match Arguments.get_one::<String>("Year") {
                Some(Year) => Year
                    .parse()
                    .map_err(|_| Failure::New("Argument.Year", Year.clone()))?,
                None => UsageStatistics::ThisYear(),
            };
            let Period = UsageStatistics::Year(Year, UsageStatistics::Now())?;
            let Found = Gathered(Server, KeyFile, Period).await?;
            if JsonMode {
                Output::Line(json!(Found));
                return Ok(());
            }
            let Animated = std::io::stdout().is_terminal();
            for Row in Found.Review(Locale, Year).Rows {
                let mut Text = Text::default();
                Text.Row(Row);
                Output::Show(&Text);
                if Animated {
                    tokio::time::sleep(ReviewPace).await;
                }
            }
            Ok(())
        }
        ClientOperation::Update => {
            let Found = Update::Check(Server, !Arguments.get_flag("Check")).await?;
            if JsonMode {
                Output::Line(json!({"Release":Found.Release,"State":Found.Name()}));
            } else {
                Output::Line(Found.Text(Locale));
            }
            Ok(())
        }
        ClientOperation::ReleaseNotes => {
            if std::io::stdout().is_terminal() {
                let mut Text = Text::default();
                crate::Terminal::RenderMarkdown(&mut Text, ReleaseNotes);
                Output::Show(&Text);
            } else {
                Output::Text(ReleaseNotes);
            }
            Ok(())
        }
        ClientOperation::Failures => {
            let mut Failures = Failures()?;
            Failures.reverse();
            if JsonMode {
                Output::Line(json!(Failures));
            } else {
                Output::Show(&List(&Failures));
            }
            Ok(())
        }
        ClientOperation::Check => {
            let Checks = Inspect(Server, KeyFile).await;
            let Passed = Checks.iter().all(|Check| Check.State != "Failed");
            if JsonMode {
                Output::Line(json!(Checks.iter().map(Check::Value).collect::<Vec<_>>()));
            } else {
                Output::Show(&Report(Locale, &Checks));
            }
            if Passed {
                return Ok(());
            }
            Err(Failure::New("Client.Check", "A check failed"))
        }
    }
}

async fn Gathered(Server: &str, KeyFile: &Path, Period: (u64, u64)) -> Result<Statistics> {
    let Client = ClientPort::ConnectRemote(Server, KeyFile).await?;
    let Found = UsageStatistics::Gather(&Client, Period.0, Period.1).await;
    Client.Shutdown().await;
    Found
}
fn FailuresPath() -> Result<PathBuf> {
    Ok(StateHome()?.join("failures.json"))
}
fn Failures() -> Result<Vec<Value>> {
    match std::fs::read(FailuresPath()?) {
        Ok(Bytes) => serde_json::from_slice(&Bytes).map_err(Fault),
        Err(Error) if Error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(Error) => Err(Fault(Error)),
    }
}
/// Keeps a failure that ended a command, without its arguments.
pub(super) fn Record(Command: &str, Error: &Failure) -> Result<()> {
    let Path = FailuresPath()?;
    let mut Kept = Failures()?;
    if Kept.len() >= KeptFailures {
        Kept.drain(..=Kept.len() - KeptFailures);
    }
    let Time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(Fault)?;
    Kept.push(
        json!({"AtUnixMs":Time.as_millis() as u64,"Version":env!("CARGO_PKG_VERSION"),
        "Command":Command,"Code":Error.Code,"Message":Error.Details}),
    );
    if let Some(Parent) = Path.parent() {
        std::fs::create_dir_all(Parent).map_err(Fault)?;
    }
    crate::Durable::ReplaceFile(&Path, &serde_json::to_vec(&Kept).map_err(Fault)?).map_err(Fault)
}
fn List(Failures: &[Value]) -> Text {
    let mut Text = Text::default();
    for Failure in Failures {
        let mut Row = Vec::new();
        for (Name, Role) in [
            ("Command", Role::Plain),
            ("Code", Role::Bad),
            ("Message", Role::Dim),
        ] {
            if let Some(Field) = Failure[Name].as_str() {
                Row.push(Span(Field, Role));
                Row.push(Plain("  "));
            }
        }
        Text.Row(Row);
    }
    Text
}

/// One thing this client needs or uses.
struct Check {
    Name: &'static str,
    /// `completed`, `failed`, or `omitted` for something optional that is absent.
    State: &'static str,
    Detail: String,
}
impl Check {
    fn Value(&self) -> Value {
        json!({"Name":self.Name,"State":self.State,"Detail":self.Detail})
    }
    fn Of(Name: &'static str, Result: std::result::Result<String, String>) -> Self {
        match Result {
            Ok(Detail) => Self {
                Name,
                State: "Completed",
                Detail,
            },
            Err(Detail) => Self {
                Name,
                State: "Failed",
                Detail,
            },
        }
    }
    fn Program(Name: &'static str, File: &str) -> Self {
        match Found(File) {
            Some(Path) => Self::Of(Name, Ok(Path.display().to_string())),
            None => Self {
                Name,
                State: "Omitted",
                Detail: File.into(),
            },
        }
    }
}
/// A program on the search path.
fn Found(File: &str) -> Option<PathBuf> {
    let File = format!("{File}{}", std::env::consts::EXE_SUFFIX);
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|Directory| Directory.join(&File))
        .find(|Path| Path.is_file())
}
async fn Inspect(Server: &str, KeyFile: &Path) -> Vec<Check> {
    let Text = |Error: Failure| format!("{}: {}", Error.Code, Error.Details);
    let mut Checks = vec![Check::Of(
        "Version",
        std::env::current_exe()
            .map(|Path| format!("{}  {}", env!("CARGO_PKG_VERSION"), Path.display()))
            .map_err(|Error| Error.to_string()),
    )];
    // The settings were read before this command ran.
    Checks.push(Check::Of(
        "Settings",
        ArmillaryClient::Profile::SettingsPath()
            .map(|Path| Path.display().to_string())
            .map_err(Text),
    ));
    Checks.push(Check::Of(
        "State",
        StateHome().map_err(Text).and_then(|Path| {
            std::fs::create_dir_all(&Path)
                .and_then(|()| tempfile::NamedTempFile::new_in(&Path))
                .map(|_| Path.display().to_string())
                .map_err(|Error| Error.to_string())
        }),
    ));
    Checks.push(Check::Of(
        "Server",
        Connect(Server, KeyFile).await.map_err(Text),
    ));
    for (Name, File) in [("git", "git"), ("github", "gh")] {
        Checks.push(Check::Program(Name, File));
    }
    Checks
}
async fn Connect(Server: &str, KeyFile: &Path) -> Result<String> {
    let Client = ClientPort::ConnectRemote(Server, KeyFile).await?;
    let Found = async {
        let Meta = Client.Discover().await?;
        let Principal = super::PrincipalOf(&Client).await?;
        Ok(format!("{Server}  {}  {Principal}", Meta.ServerInstanceId))
    }
    .await;
    Client.Shutdown().await;
    Found
}
fn Report(Locale: &Locale, Checks: &[Check]) -> Text {
    let mut Text = Text::default();
    for Check in Checks {
        let Label = Locale.T(match Check.Name {
            "Version" => M::ClientVersion,
            "Settings" => M::ClientSettings,
            "State" => M::ClientState,
            "Server" => M::Server,
            "git" => M::ClientGit,
            _ => M::ClientGithub,
        });
        let mut Row = crate::Present::State(Locale, Check.State);
        Row.push(Plain(format!("  {Label}  ")));
        Row.push(Dim(&Check.Detail));
        Text.Row(Row);
    }
    Text
}
