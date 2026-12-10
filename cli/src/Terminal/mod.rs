//! Explicit full-screen client. Models and tools remain behind ClientPort.
mod Controller;
pub mod Editor;
mod Frames;
mod Herdr;
pub mod Keys;
mod Markdown;
pub(crate) use Markdown::render as renderMarkdown;
mod Panes;
mod Preferences;
mod SkyClock;
pub use SkyClock::systemClock;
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
    pub session: Option<String>,
    pub language: String,
}
pub fn checkTerminal(json: bool) -> Result<()> {
    if json || !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(Failure::new(
            "terminal.tty",
            "Interactive mode requires terminal input/output without --json",
        ));
    }
    Ok(())
}
pub(crate) fn ioError(error: impl std::fmt::Display) -> Failure {
    Failure::new("file.terminal", error.to_string())
}
/// Returns the terminal to its normal screen and mode. This runs while leaving,
/// also from the panic hook, where a terminal that refuses has no further
/// remedy and the original fault is the one to report.
fn restore() {
    if ENHANCED_KEYS {
        let _ = execute!(io::stdout(), PopKeyboardEnhancementFlags);
    }
    let _ = execute!(
        io::stdout(),
        DisableBracketedPaste,
        DisableMouseCapture,
        LeaveAlternateScreen,
        Show
    );
    let _ = disable_raw_mode();
}
/// Whether the terminal may be asked to tell key combinations apart. A Windows console
/// always does, and refuses the request.
const ENHANCED_KEYS: bool = cfg!(not(windows));
struct Guard;
impl Guard {
    fn enter() -> Result<Self> {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore();
            previous(info);
        }));
        let guard = Self;
        enable_raw_mode().map_err(ioError)?;
        execute!(
            io::stdout(),
            EnterAlternateScreen,
            EnableBracketedPaste,
            EnableMouseCapture
        )
        .map_err(ioError)?;
        if ENHANCED_KEYS {
            let flags = KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES;
            execute!(io::stdout(), PushKeyboardEnhancementFlags(flags)).map_err(ioError)?;
        }
        Ok(guard)
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        restore();
    }
}
/// What the interface opens on.
pub struct Opening<'a> {
    /// The Session named on the command line; without one the interface opens on the lobby.
    pub session: Option<&'a str>,
    /// The Session selected last on this Host.
    pub last: Option<&'a str>,
    /// The folder of this computer the interface was started in.
    pub folder: Option<ArmillaryProtocol::Folder>,
    /// Whether this computer is connected to the Host.
    pub connection: Option<tokio::sync::watch::Receiver<bool>>,
    /// The options the client was started with, which a command reopening the interface repeats.
    pub options: Vec<String>,
    /// The automatic updates of this client.
    pub(crate) update: Option<crate::App::Updates>,
}
/// What the sky clock of the interface is set to: the place it is observed
/// from, when one was saved, and the elements kept off its stage.
pub struct Scenery {
    pub location: Option<crate::Sky::Location>,
    pub without: Vec<crate::Sky::StageRendering::Element>,
    pub limits: crate::Sky::StageRendering::Limits,
}
/// The colours the operator chose for an interface that keeps its state in `directory`.
pub(crate) fn chosenDepth(directory: &Path) -> Result<Option<crate::Present::Depth>> {
    Ok(Preferences::Preferences::load(directory)?.colorMode)
}
/// The key map the interface reads when none is named.
fn keysPath(directory: &Path) -> std::path::PathBuf {
    directory.join("preferences/keys.json")
}
pub async fn run(
    client: ClientPort,
    language: &str,
    scope: &str,
    opening: Opening<'_>,
    keyFile: Option<&Path>,
    host: &str,
    scenery: Scenery,
) -> Result<Selection> {
    checkTerminal(false)?;
    let saved = keysPath(&crate::App::State::stateHome()?.join("terminal"));
    let keyFile = keyFile.or_else(|| saved.is_file().then_some(saved.as_path()));
    let keys = Keys::Keys::load(keyFile)?;
    let session = opening.session;
    let mut app = Controller::App::new(client, language, scope, host, keys, session)?;
    if let Some(location) = scenery.location {
        app.location = location;
    }
    app.stageWithout = scenery.without;
    app.stageLimits = scenery.limits;
    app.lastSession = opening.last.map(str::to_owned);
    // The console of the Host: where the environment says, else where the client reaches it.
    app.web = std::env::var("ARMILLARY_WEB_URL")
        .ok()
        .or_else(|| host.starts_with("http").then(|| host.to_owned()));
    // The lots of the stage differ from one start of the interface to the next.
    app.stageSeed = Some(SkyClock::systemClock().to_bits());
    app.herdr = Herdr::Reporter::within(|name| std::env::var(name).ok(), opening.options);
    app.update = opening.update;
    app.folder = opening.folder;
    if app.folder.is_some()
        && let Some(greeting) = crate::App::Desk::greeting()
    {
        app.notice = greeting;
    }
    app.connection = opening.connection;
    let _guard = Guard::enter()?;
    app.run(session).await
}
