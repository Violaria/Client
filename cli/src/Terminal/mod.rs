//! Explicit full-screen client. Models and tools remain behind ClientPort.
mod Avatar;
mod Controller;
pub mod Editor;
mod Frames;
mod Herdr;
pub mod Keys;
mod Markdown;
mod Overview;
pub(crate) use Markdown::Render as RenderMarkdown;
mod Panes;
mod Preferences;
mod Sidebar;
mod SkyClock;
pub use SkyClock::SystemClock;
pub mod Store;
mod Style;
mod TerminalView;
mod Theme;
mod ToolPresentation;
pub mod View;
mod Vim;
use crate::{
    Ports::ClientPort,
    Transport::{Failure, Result},
};
use crossterm::{
    cursor::Show,
    event::{
        DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
        KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
    },
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use std::{
    io::{self, IsTerminal},
    path::Path,
};
pub struct Selection {
    pub Session: Option<String>,
    pub Language: String,
}
pub fn CheckTerminal(Json: bool) -> Result<()> {
    if Json || !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(Failure::New(
            "Terminal.Tty",
            "Interactive mode requires terminal input/output without --json",
        ));
    }
    Ok(())
}
pub(crate) fn IoError(Error: impl std::fmt::Display) -> Failure {
    Failure::New("File.Terminal", Error.to_string())
}
/// Returns the terminal to its normal screen and mode. This runs while leaving,
/// also from the panic hook, where a terminal that refuses has no further
/// remedy and the original fault is the one to report.
fn Restore() {
    if EnhancedKeys && execute!(io::stdout(), PopKeyboardEnhancementFlags).is_err() {
        crate::Output::Notice("Terminal restoration failed");
    }
    if execute!(
        io::stdout(),
        DisableBracketedPaste,
        DisableMouseCapture,
        LeaveAlternateScreen,
        Show
    )
    .is_err()
    {
        crate::Output::Notice("Terminal restoration failed");
    }
    if disable_raw_mode().is_err() {
        crate::Output::Notice("Terminal restoration failed");
    }
}
/// Whether the terminal may be asked to tell key combinations apart. A Windows console
/// always does, and refuses the request.
const EnhancedKeys: bool = cfg!(not(windows));
struct Guard;
impl Guard {
    fn Enter() -> Result<Self> {
        let Previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |Info| {
            Restore();
            Previous(Info);
        }));
        let Held = Self;
        enable_raw_mode().map_err(IoError)?;
        execute!(
            io::stdout(),
            EnterAlternateScreen,
            EnableBracketedPaste,
            EnableMouseCapture
        )
        .map_err(IoError)?;
        if EnhancedKeys {
            let Flags = KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES;
            execute!(io::stdout(), PushKeyboardEnhancementFlags(Flags)).map_err(IoError)?;
        }
        Ok(Held)
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        Restore();
    }
}
/// What the interface opens on.
pub struct Opening<'a> {
    /// The Session named on the command line; without one the interface opens on the lobby.
    pub Session: Option<&'a str>,
    /// The Session selected last on this Host.
    pub Last: Option<&'a str>,
    /// The folder of this device the interface was started in.
    pub Folder: Option<ArmillaryProtocol::Folder>,
    /// Whether this device is connected to the Host.
    pub Connection: Option<tokio::sync::watch::Receiver<bool>>,
    /// The options the client was started with, which a command reopening the interface repeats.
    pub Options: Vec<String>,
    /// The automatic updates of this client.
    pub(crate) Update: Option<crate::App::Updates>,
}
/// What the sky clock of the interface is set to: the place it is observed
/// from, when one was saved, and the elements kept off its stage.
pub struct Scenery {
    pub Location: Option<crate::Sky::Location>,
    pub Without: Vec<crate::Sky::StageRendering::Element>,
    pub Limits: crate::Sky::StageRendering::Limits,
}
/// The colours the operator chose for an interface that keeps its state in `directory`.
pub(crate) fn ChosenDepth(Directory: &Path) -> Result<Option<crate::Present::Depth>> {
    Ok(Preferences::Preferences::Load(Directory)?.ColorMode)
}
/// The key map the interface reads when none is named.
fn KeysPath(Directory: &Path) -> std::path::PathBuf {
    Directory.join("preferences/keys.json")
}
pub async fn Run(
    Client: ClientPort,
    Language: &str,
    Scope: &str,
    Opening: Opening<'_>,
    KeyFile: Option<&Path>,
    Host: &str,
    Scenery: Scenery,
) -> Result<Selection> {
    CheckTerminal(false)?;
    let Saved = KeysPath(&crate::App::State::StateHome()?.join("terminal"));
    let KeyFile = KeyFile.or_else(|| Saved.is_file().then_some(Saved.as_path()));
    let Keys = Keys::Keys::Load(KeyFile)?;
    let Session = Opening.Session;
    let mut App = Controller::App::New(Client, Language, Scope, Host, Keys, Session)?;
    if let Some(Location) = Scenery.Location {
        App.Location = Location;
    }
    App.StageWithout = Scenery.Without;
    App.StageLimits = Scenery.Limits;
    App.LastSession = Opening.Last.map(str::to_owned);
    // The console of the Host: where the environment says, else where the client reaches it.
    App.Web = std::env::var("ARMILLARY_WEB_URL")
        .ok()
        .or_else(|| Host.starts_with("http").then(|| Host.to_owned()));
    // The lots of the stage differ from one start of the interface to the next.
    App.StageSeed = Some(SkyClock::SystemClock().to_bits());
    App.Herdr = Herdr::Reporter::Within(|Name| std::env::var(Name).ok(), Opening.Options);
    App.Update = Opening.Update;
    App.Folder = Opening.Folder;
    if App.Folder.is_some()
        && let Some(Greeting) = crate::App::Desk::Greeting()
    {
        App.Notice = Greeting;
    }
    App.Connection = Opening.Connection;
    let _Guard = Guard::Enter()?;
    App.Run(Session).await
}
