//! GNOME and KDE show their screens and take input only with the consent of
//! the person. The desktop asks once, and hands out a ticket that opens the
//! next session without a question. One session of this client serves the
//! pictures, the keyboard and mouse, and the clipboard.
use super::{
    Durable, Profile,
    Video::Desktop::{Wayland, Whole},
};
use ArmillaryHid::Software::{
    Event,
    Linux::{Control, First, Key, Place, Shown},
    Part,
    Portal::{Done, Refused},
    Wayland::Buttons,
};
use std::{
    collections::HashMap,
    fs::File,
    io::{self, BufRead, BufReader, ErrorKind, Write},
    os::{
        fd::OwnedFd,
        unix::net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};
use zbus::{
    MatchRule,
    blocking::{Connection, MessageIterator, Proxy},
    message::Type,
    zvariant::{self, OwnedObjectPath, OwnedValue, Value},
};

const Service: &str = "org.freedesktop.portal.Desktop";
const Object: &str = "/org/freedesktop/portal/desktop";
const Remote: &str = "org.freedesktop.portal.RemoteDesktop";
const Cast: &str = "org.freedesktop.portal.ScreenCast";
const Board: &str = "org.freedesktop.portal.Clipboard";
/// A keyboard and a mouse, as the desktop numbers them.
const Devices: u32 = 3;
/// How long a request waits for a session that needs no question.
const Brief: Duration = Duration::from_secs(4);
/// How long the desktop counts as open after a look at it.
const Recent: Duration = Duration::from_millis(300);
/// The forms in which the clipboard offers its text.
const Kinds: [&str; 2] = ["text/plain;charset=utf-8", "UTF8_STRING"];

type Options<'a> = HashMap<&'a str, Value<'a>>;
type Answers = HashMap<String, OwnedValue>;

enum State {
    /// Nobody asked the person yet.
    Idle,
    /// Since when the desktop works on a session.
    Asking(Instant),
    Open(Arc<Desk>),
    /// The person said no, or stopped the session. That holds until the
    /// client starts again.
    Withheld,
}
static Now: (Mutex<State>, Condvar) = (Mutex::new(State::Idle), Condvar::new());

fn Failed(Cause: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::other(Cause)
}

/// One monitor that the person shares.
struct Stream {
    Node: u32,
    Area: [i64; 4],
}
pub(crate) struct Desk {
    Link: Connection,
    Session: OwnedObjectPath,
    Streams: Vec<Stream>,
    /// Where all monitors were when the session began, which keeps the places
    /// of its own from then.
    Layout: Vec<[i64; 4]>,
    /// Whether the person lets this client use the keyboard and mouse.
    Input: bool,
    /// Whether the clipboard is part of the session.
    Shares: bool,
    /// What the clipboard holds on behalf of this client.
    Copied: Arc<Mutex<String>>,
    Ended: Arc<AtomicBool>,
}

fn Ticket() -> io::Result<PathBuf> {
    let Home = Profile::StateHome().map_err(|Cause| io::Error::other(Cause.Code))?;
    Ok(Home.join("desktop-consent"))
}
/// Calls a part of the desktop that answers later, once the person decided.
fn Request<A: serde::Serialize + zvariant::DynamicType>(
    Link: &Connection,
    (Interface, Method): (&str, &str),
    Body: impl FnOnce(Value<'static>) -> A,
) -> io::Result<Answers> {
    static Count: AtomicU32 = AtomicU32::new(0);
    let Token = format!("armillary{}", Count.fetch_add(1, Ordering::Relaxed));
    let Own = Link.unique_name().ok_or(ErrorKind::NotConnected)?;
    let Own = Own.trim_start_matches(':').replace('.', "_");
    // Listening first, as the answer can come before the call returns.
    let Path = format!("{Object}/request/{Own}/{Token}");
    let mut Listener = Signals(Link, "org.freedesktop.portal.Request", "Response", &Path)?;
    Link.call_method(
        Some(Service),
        Object,
        Some(Interface),
        Method,
        &Body(Token.into()),
    )
    .map_err(Failed)?;
    let Answer = Listener.next().ok_or(ErrorKind::NotConnected)?;
    let Answer = Answer.map_err(Failed)?;
    let (Code, Results): (u32, Answers) = Answer.body().deserialize().map_err(Failed)?;
    match Code {
        0 => Ok(Results),
        _ => Err(ErrorKind::PermissionDenied.into()),
    }
}
fn Signals(
    Link: &Connection,
    Interface: &str,
    Name: &str,
    Path: &str,
) -> io::Result<MessageIterator> {
    let Rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(Interface.to_owned())
        .and_then(|Rule| Rule.member(Name.to_owned()))
        .and_then(|Rule| Rule.path(Path.to_owned()))
        .map_err(Failed)?
        .build();
    MessageIterator::for_match_rule(Rule, Link, Some(16)).map_err(Failed)
}
/// The monitors in the answer of the desktop.
fn Streams(Answers: &Answers) -> Vec<Stream> {
    let Listed: Option<Vec<(u32, Answers)>> = Answers
        .get("streams")
        .and_then(|Listed| Listed.try_clone().ok()?.try_into().ok());
    let Pair = |Told: &Answers, Name| -> Option<(i32, i32)> {
        Told.get(Name)?.try_clone().ok()?.try_into().ok()
    };
    Listed
        .into_iter()
        .flatten()
        .filter_map(|(Node, Told)| {
            let (Left, Top) = Pair(&Told, "position")?;
            let (Width, Height) = Pair(&Told, "size")?;
            Some(Stream {
                Node,
                Area: [Left, Top, Width, Height].map(i64::from),
            })
        })
        .collect()
}

impl Desk {
    /// Opens a session, with a question to the person unless a ticket is left.
    fn Open() -> io::Result<Self> {
        let Link = Connection::session().map_err(Failed)?;
        let Made = Request(&Link, (Remote, "CreateSession"), |Token| {
            (Options::from([
                ("handle_token", Token),
                ("session_handle_token", "armillary".into()),
            ]),)
        })?;
        let Session = Made
            .get("session_handle")
            .and_then(|Name| <&str>::try_from(Name).ok())
            .and_then(|Name| OwnedObjectPath::try_from(Name.to_owned()).ok())
            .ok_or(ErrorKind::InvalidData)?;
        let Ticket = Ticket()?;
        let Left = std::fs::read_to_string(&Ticket).ok();
        Request(&Link, (Remote, "SelectDevices"), |Token| {
            let mut Options = Options::from([
                ("handle_token", Token),
                ("types", Devices.into()),
                // Until the person withdraws it.
                ("persist_mode", 2_u32.into()),
            ]);
            if let Some(Left) = Left {
                Options.insert("restore_token", Left.into());
            }
            (&Session, Options)
        })?;
        Request(&Link, (Cast, "SelectSources"), |Token| {
            let Options = Options::from([
                ("handle_token", Token),
                // Whole monitors, with the pointer in the picture.
                ("types", 1_u32.into()),
                ("cursor_mode", 2_u32.into()),
                ("multiple", true.into()),
            ]);
            (&Session, Options)
        })?;
        let Asked = Link.call_method(
            Some(Service),
            Object,
            Some(Board),
            "RequestClipboard",
            &(&Session, Options::new()),
        );
        let Layout = Layout()?;
        let Answers = Request(&Link, (Remote, "Start"), |Token| {
            (&Session, "", Options::from([("handle_token", Token)]))
        })?;
        let Given = |Name| u32::try_from(Answers.get(Name)?).ok();
        let Input = Given("devices").is_some_and(|Given| Given & Devices == Devices);
        let Next = Answers
            .get("restore_token")
            .and_then(|Next| <&str>::try_from(Next).ok());
        match Next {
            Some(Next) if Input => {
                let Folder = Ticket.parent().ok_or(ErrorKind::NotFound)?;
                super::CreateDirectories(Folder)?;
                Durable::ReplaceFile(&Ticket, Next.as_bytes())?;
            }
            // A ticket without the input would never ask for it again.
            _ => match std::fs::remove_file(&Ticket) {
                Err(Cause) if Cause.kind() != ErrorKind::NotFound => return Err(Cause),
                _ => {}
            },
        }
        // Some desktops leave out whether they share the clipboard.
        let Shares = match Answers.get("clipboard_enabled") {
            Some(Told) => bool::try_from(Told).is_ok_and(|Told| Told),
            None => Asked.is_ok(),
        };
        let Desk = Self {
            Streams: Streams(&Answers),
            Layout,
            Input,
            Link,
            Session,
            Shares,
            Copied: Arc::default(),
            Ended: Arc::default(),
        };
        Listen(&Desk)?;
        if Desk.Input {
            Desk.Introduce()?;
        }
        Ok(Desk)
    }
    /// The desktop adds the keyboard and mouse with their first event. On a
    /// computer without any of its own, programs miss that event, so it is one
    /// that changes nothing.
    fn Introduce(&self) -> io::Result<()> {
        const Shift: u8 = 225;
        for Event in [
            Event::Press(Part::Key(Shift)),
            Event::Release(Part::Key(Shift)),
            Event::By(1, 0),
            Event::By(-1, 0),
        ] {
            self.Deliver(Event, [0; 4])?;
        }
        Ok(())
    }
    pub(crate) fn Ended(&self) -> bool {
        self.Ended.load(Ordering::Acquire)
    }
    /// The pictures of a monitor, when the person shares it.
    pub(crate) fn Node(&self, Area: [i64; 4]) -> Option<u32> {
        let Found = self.Streams.iter().find(|Stream| Stream.Area == Area);
        Found.map(|Stream| Stream.Node)
    }
    /// A connection to the pictures of this session alone.
    pub(crate) fn Pictures(&self) -> io::Result<OwnedFd> {
        let Body = (&self.Session, Options::new());
        let Answer = self
            .Link
            .call_method(
                Some(Service),
                Object,
                Some(Cast),
                "OpenPipeWireRemote",
                &Body,
            )
            .map_err(Failed)?;
        let Given: zvariant::OwnedFd = Answer.body().deserialize().map_err(Failed)?;
        Ok(Given.into())
    }
    fn Tell<A: serde::Serialize + zvariant::DynamicType>(
        &self,
        Method: &str,
        Body: &A,
    ) -> io::Result<()> {
        let Sent = self
            .Link
            .call_method(Some(Service), Object, Some(Remote), Method, Body);
        let Err(Cause) = Sent else {
            return Ok(());
        };
        // The desktop takes nothing more once the session ended, and the word
        // of that may still be on its way.
        let Start = Instant::now();
        while !self.Ended() {
            if Start.elapsed() > Duration::from_millis(200) {
                return Err(Failed(Cause));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Err(ErrorKind::PermissionDenied.into())
    }
    fn Change(&self, Part: Part, Down: bool) -> io::Result<()> {
        let (Method, Code) = match Part {
            Part::Button(Number) => (
                "NotifyPointerButton",
                Buttons.clone().nth(Number.into()).map(|Code| Code as i32),
            ),
            Part::Key(Usage) => (
                "NotifyKeyboardKeycode",
                Key(Usage).map(|Code| (Code - First).into()),
            ),
            Part::Control(Usage) => (
                "NotifyKeyboardKeycode",
                Control(Usage).map(|Code| (Code - First).into()),
            ),
            Part::Letter(Letter) => ("NotifyKeyboardKeysym", Some(Symbol(Letter))),
        };
        let Code = Code.ok_or(ErrorKind::Unsupported)?;
        self.Tell(
            Method,
            &(&self.Session, Options::new(), Code, u32::from(Down)),
        )
    }
    fn Deliver(&self, Event: Event, Whole: [i64; 4]) -> io::Result<()> {
        let Session = &self.Session;
        match Event {
            Event::Press(Part) => self.Change(Part, true),
            Event::Release(Part) => self.Change(Part, false),
            Event::By(X, Y) => self.Tell(
                "NotifyPointerMotion",
                &(Session, Options::new(), f64::from(X), f64::from(Y)),
            ),
            Event::To(X, Y) => {
                let (Node, [X, Y]) =
                    Spot(&self.Streams, Whole, [X, Y]).ok_or(ErrorKind::PermissionDenied)?;
                self.Tell(
                    "NotifyPointerMotionAbsolute",
                    &(Session, Options::new(), Node, X, Y),
                )
            }
            // Down counts as more.
            Event::Wheel(Steps) => self.Tell(
                "NotifyPointerAxisDiscrete",
                &(Session, Options::new(), 0_u32, -i32::from(Steps)),
            ),
        }
    }
}
/// The number that X11 gives a character, which the desktops use as well.
fn Symbol(Letter: char) -> i32 {
    match Letter {
        '\n' | '\r' => 0xff0d,
        '\t' => 0xff09,
        ' '..='~' | '\u{a0}'..='\u{ff}' => Letter as i32,
        _ => 0x0100_0000 + Letter as i32,
    }
}
/// The monitor at a place of the whole desktop, and the place on it.
fn Spot(Streams: &[Stream], Whole: [i64; 4], At: [u16; 2]) -> Option<(u32, [f64; 2])> {
    let Full = f64::from(u16::MAX);
    let Place = [0, 1].map(|Side| {
        let Last = (Whole[Side + 2] - 1).max(0) as f64;
        Whole[Side] as f64 + f64::from(At[Side]) / Full * Last
    });
    Streams.iter().find_map(|Stream| {
        let On = [0, 1].map(|Side| Place[Side] - Stream.Area[Side] as f64);
        let Within = [0, 1].iter().all(|Side| {
            let Far = Stream.Area[*Side + 2] as f64;
            (0.0..Far).contains(&On[*Side])
        });
        Within.then_some((Stream.Node, On))
    })
}

/// Gives the text to every program that pastes, and notes the end of the
/// session. A lock screen ends it and the ticket opens it again; otherwise the
/// person did.
fn Listen(Desk: &Desk) -> io::Result<()> {
    let Rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(Service)
        .map_err(Failed)?
        .build();
    let Signals = MessageIterator::for_match_rule(Rule, &Desk.Link, Some(64)).map_err(Failed)?;
    let (Link, Session) = (Desk.Link.clone(), Desk.Session.clone());
    let (Copied, Ended) = (Desk.Copied.clone(), Desk.Ended.clone());
    std::thread::spawn(move || {
        for Signal in Signals.map_while(Result::ok) {
            let Head = Signal.header();
            match Head.member().map(|Name| Name.as_str()) {
                Some("Closed") if Head.path().is_some_and(|Path| *Path == *Session) => break,
                Some("SelectionTransfer") => {
                    let Told = Signal.body().deserialize();
                    if let Ok((_, _, Serial)) = Told as zbus::Result<(OwnedObjectPath, String, u32)>
                    {
                        // A program that stops reading gets nothing more.
                        drop(Give(&Link, &Session, Serial, &Copied));
                    }
                }
                _ => {}
            }
        }
        Ended.store(true, Ordering::Release);
        if Locking() {
            return;
        }
        let mut State = crate::DeviceStateLock(&Now.0);
        if matches!(&*State, State::Open(Desk) if Arc::ptr_eq(&Desk.Ended, &Ended)) {
            *State = State::Withheld;
        }
    });
    Ok(())
}
fn Give(
    Link: &Connection,
    Session: &OwnedObjectPath,
    Serial: u32,
    Copied: &Mutex<String>,
) -> io::Result<()> {
    let (To, At, By) = (Some(Service), Object, Some(Board));
    let Answer = Link
        .call_method(To, At, By, "SelectionWrite", &(Session, Serial))
        .map_err(Failed)?;
    let Given: zvariant::OwnedFd = Answer.body().deserialize().map_err(Failed)?;
    let Text = crate::DeviceStateLock(Copied).clone();
    let Written = File::from(OwnedFd::from(Given)).write_all(Text.as_bytes());
    let End = (Session, Serial, Written.is_ok());
    Link.call_method(To, At, By, "SelectionWriteDone", &End)
        .map_err(Failed)?;
    Written
}

/// Whether the lock screen comes up. GNOME ends and refuses sessions shortly
/// before it says that it is locked.
fn Locking() -> bool {
    let Start = Instant::now();
    while Start.elapsed() < Duration::from_secs(2) {
        if !Shown() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    false
}
/// Starts a session in the background, as the person may take their time.
fn Begin(State: &mut State) {
    let Before = std::mem::replace(State, State::Asking(Instant::now()));
    std::thread::spawn(|| {
        if let State::Open(Old) = Before {
            // The desktop ends a session with its connection.
            drop(Old.Link.clone().close());
        }
        let Opened = Desk::Open();
        *crate::DeviceStateLock(&Now.0) = match Opened {
            Ok(Desk) => State::Open(Arc::new(Desk)),
            // The ticket opens the next one after the lock screen.
            Err(_) if Locking() => State::Idle,
            Err(Cause) => {
                crate::Diagnostic(format_args!("The desktop is not shared ({Cause})"));
                State::Withheld
            }
        };
        Now.1.notify_all();
    });
}
/// Whether the desktop can share its screens. The person is asked once, on
/// the first look for screens after the client started.
pub(crate) fn Ask() -> bool {
    static Able: OnceLock<()> = OnceLock::new();
    if Able.get().is_none() {
        let Found = Connection::session().and_then(|Link| {
            Proxy::new(&Link, Service, Object, Remote)?.get_property::<u32>("version")
        });
        if Found.is_err() {
            return false;
        }
        Able.get_or_init(|| ());
    }
    let mut State = crate::DeviceStateLock(&Now.0);
    if matches!(*State, State::Idle) {
        Begin(&mut State);
    }
    true
}
/// The session, when the person agreed to one.
pub(crate) fn Enter() -> io::Result<Arc<Desk>> {
    let Layout = Layout()?;
    let Start = Instant::now();
    let mut State = crate::DeviceStateLock(&Now.0);
    loop {
        let Since = match &*State {
            State::Open(Desk) if !Desk.Ended() && Desk.Layout == Layout => {
                return Ok(Desk.clone());
            }
            State::Idle if !Ticket()?.exists() => return Err(ErrorKind::PermissionDenied.into()),
            State::Withheld => return Err(ErrorKind::PermissionDenied.into()),
            State::Asking(Since) => *Since,
            State::Open(_) | State::Idle => {
                // The desktop refuses a session under its lock screen.
                if !Shown() {
                    return Err(ErrorKind::PermissionDenied.into());
                }
                Begin(&mut State);
                continue;
            }
        };
        // A question to the person takes longer than anybody waits here.
        let Left = Brief
            .checked_sub(Since.elapsed().max(Start.elapsed()))
            .ok_or(ErrorKind::PermissionDenied)?;
        let Waited = Now.1.wait_timeout(State, Left);
        State = Waited.map_err(|_| ErrorKind::BrokenPipe)?.0;
    }
}
/// Where the monitors are now.
fn Layout() -> io::Result<Vec<[i64; 4]>> {
    Ok(Wayland::Desk::Open(&Socket().ok_or(ErrorKind::NotConnected)?)?.Areas())
}
/// The desktop that asks the person, when this computer runs one.
fn Socket() -> Option<PathBuf> {
    match Place::Find()? {
        Place::Wayland(Socket) => Some(Socket),
        Place::X11 { .. } => None,
    }
}
/// Whether the desktop takes characters that its keyboard layout lacks. GNOME
/// drops them without a word, and they go over the clipboard there.
pub(crate) fn AnyLetter() -> bool {
    let Limited = || Some(Wayland::Desk::Open(&Socket()?).ok()?.Gnome);
    !Limited().is_some_and(|Limited| Limited)
}
/// Whether the desktop waits for the consent of the person.
pub(crate) fn Withheld() -> bool {
    let Asks = || Some(!Wayland::Desk::Open(&Socket()?).ok()?.Free());
    Asks().is_some_and(|Asks| Asks) && Enter().is_err()
}
/// Puts text on the clipboard, when a session shares it.
pub(crate) fn Copy(Text: &str) -> bool {
    let Open = match &*crate::DeviceStateLock(&Now.0) {
        State::Open(Desk) if Desk.Shares && !Desk.Ended() => Desk.clone(),
        _ => return false,
    };
    Text.clone_into(&mut crate::DeviceStateLock(&Open.Copied));
    let Forms = Options::from([("mime_types", Value::from(Kinds.to_vec()))]);
    let Body = (&Open.Session, Forms);
    let Link = &Open.Link;
    Link.call_method(Some(Service), Object, Some(Board), "SetSelection", &Body)
        .is_ok()
}

/// How the input gets to the desktop.
pub(crate) enum Way {
    /// Every program may send it.
    Free,
    /// The client sends it, for the process that comes to this socket.
    Door(PathBuf),
}
/// Finds the way, or tells that the person has to act first.
pub(crate) fn Way() -> io::Result<Way> {
    let Place = Place::Find().ok_or(ErrorKind::NotConnected)?;
    if Place.Title().is_some() {
        return Ok(Way::Free);
    }
    if !Enter()?.Input {
        return Err(ErrorKind::PermissionDenied.into());
    }
    static Listening: Mutex<Option<PathBuf>> = Mutex::new(None);
    let mut Kept = crate::DeviceStateLock(&Listening);
    if Kept.is_none() {
        *Kept = Some(Admit()?);
    }
    Kept.clone()
        .map(Way::Door)
        .ok_or(ErrorKind::NotFound.into())
}
/// Serves the processes that hold the keyboard and mouse. The folder belongs
/// to the signed-in person alone.
fn Admit() -> io::Result<PathBuf> {
    let Folder = Socket()
        .and_then(|Socket| Some(Socket.parent()?.to_owned()))
        .ok_or(ErrorKind::NotFound)?;
    let Door = Folder.join(format!("armillary-desktop-{}", std::process::id()));
    match std::fs::remove_file(&Door) {
        Err(Cause) if Cause.kind() != ErrorKind::NotFound => return Err(Cause),
        _ => {}
    }
    let Listener = UnixListener::bind(&Door)?;
    std::thread::spawn(move || {
        for Guest in Listener.incoming().map_while(Result::ok) {
            std::thread::spawn(move || {
                // The process at the other end reports what went wrong.
                drop(Serve(Guest));
            });
        }
    });
    Ok(Door)
}
fn Serve(Guest: UnixStream) -> io::Result<()> {
    let Desk = Enter()?;
    let Full = Whole(&Desk.Layout).ok_or(ErrorKind::NotConnected)?;
    let mut Pressed: Vec<Part> = vec![];
    let mut Reply = Guest.try_clone()?;
    let mut Ended = Ok(());
    let mut Checked = None::<Instant>;
    for Line in BufReader::new(Guest).lines().map_while(Result::ok) {
        let Sent = serde_json::from_str::<Vec<Event>>(&Line)
            .map_err(io::Error::from)
            .and_then(|Events| {
                let Presses = |Event: &Event| matches!(Event, Event::Press(_));
                let Lately = Checked.is_some_and(|Last| Last.elapsed() < Recent);
                if Events.iter().any(Presses) && !Lately {
                    // KDE hands the input of a session to its lock screen.
                    if !Shown() {
                        return Err(ErrorKind::PermissionDenied.into());
                    }
                    Checked = Some(Instant::now());
                }
                for Event in Events {
                    // What may be pressed is released in the end.
                    match Event {
                        Event::Press(Part) => Pressed.push(Part),
                        Event::Release(Part) => Pressed.retain(|Held| *Held != Part),
                        _ => {}
                    }
                    Desk.Deliver(Event, Full)?;
                }
                Ok(())
            });
        let Answer = match &Sent {
            Ok(()) => Done,
            Err(Cause) if Cause.kind() == ErrorKind::PermissionDenied => Refused,
            Err(_) => "failed",
        };
        Ended = writeln!(Reply, "{Answer}");
        if Ended.is_err() {
            break;
        }
    }
    for Part in Pressed.into_iter().rev() {
        Desk.Deliver(Event::Release(Part), Full)?;
    }
    Ended
}

#[cfg(test)]
mod Tests {
    use super::*;

    #[test]
    fn APlaceOfTheDesktopIsFoundOnItsMonitor() {
        let Areas = [[-1280, 0, 1280, 1024], [0, 0, 1920, 1080]];
        let Shared: Vec<Stream> = (40..)
            .zip(Areas)
            .map(|(Node, Area)| Stream { Node, Area })
            .collect();
        let Whole = [-1280, 0, 3200, 1080];
        assert_eq!(Spot(&Shared, Whole, [0, 0]), Some((40, [0.0, 0.0])));
        let Corner = Spot(&Shared, Whole, [u16::MAX; 2]);
        assert_eq!(Corner, Some((41, [1919.0, 1079.0])));
        // Below the smaller monitor there is nothing.
        assert_eq!(Spot(&Shared, Whole, [0, u16::MAX]), None);
        // The person kept this monitor to themselves.
        assert_eq!(Spot(&Shared[1..], Whole, [0, 0]), None);
    }
    #[test]
    fn CharactersHaveTheNumbersOfX11() {
        let Seen = ['a', 'é', '\n', '中', '🙂'].map(Symbol);
        assert_eq!(Seen, [0x61, 0xe9, 0xff0d, 0x0100_4e2d, 0x0101_f642]);
    }
    #[test]
    fn TheDesktopTellsWhatIsShared() {
        let Told = |Place: (i32, i32)| {
            HashMap::from([
                ("position", Value::from(Place)),
                ("size", Value::from((1920, 1080))),
            ])
        };
        let Listed = Value::from(vec![(46_u32, Told((0, 0))), (48, Told((1920, 0)))]);
        let Listed = OwnedValue::try_from(Listed).unwrap();
        let Found = Streams(&Answers::from([("streams".into(), Listed)]));
        let Found: Vec<_> = Found.iter().map(|Seen| (Seen.Node, Seen.Area)).collect();
        assert_eq!(
            Found,
            [(46, [0, 0, 1920, 1080]), (48, [1920, 0, 1920, 1080])]
        );
        assert!(Streams(&Answers::new()).is_empty());
    }
    /// Needs a desktop with an empty text field over its first monitor and a
    /// client program, which ARMILLARY_CLIENT names.
    #[tokio::test]
    #[ignore = "operates the desktop of a test machine"]
    async fn LiveInput() {
        use ArmillaryHid::{Contact, Keys, Report, Request};
        let Agreed = tokio::task::spawn_blocking(|| {
            let Free = matches!(Way(), Ok(Way::Free));
            assert!(Free || Ask());
            let Start = Instant::now();
            while Way().is_err() {
                assert!(Start.elapsed() < Duration::from_secs(25), "nobody agreed");
                std::thread::sleep(Duration::from_millis(100));
            }
            (Free, Start.elapsed())
        });
        let Agreed = Agreed.await.unwrap();
        // The text field opens once the question is out of the way.
        tokio::time::sleep(Duration::from_secs(4)).await;
        let Start = crate::Platform::SystemInput::LiveHand;
        let Point = |Pressed, Wheel| Report::AbsolutePointer {
            Buttons: Pressed,
            Position: Contact {
                X: 8_000,
                Y: 20_000,
            },
            Wheel,
        };
        let Pause = || tokio::time::sleep(Duration::from_millis(150));
        let mut Hand = Start().await.unwrap();
        let mut Reports = vec![Point(0, 0), Point(1, 0), Point(0, 0), Point(0, -2)];
        for Letter in "aB;".chars().chain(AnyLetter().then_some('中')) {
            Reports.push(Report::Character(Letter));
        }
        for Report in Reports {
            for Request in [Request::Send(Report), Request::Release] {
                Hand.Exchange(&Request, Duration::from_secs(1))
                    .await
                    .unwrap();
            }
            Pause().await;
        }
        let Copied = Copied("剪贴板 é🙂").await;
        for Request in [
            Request::Send(Keys::Chord("Ctrl+V").unwrap()),
            Request::Release,
        ] {
            Hand.Exchange(&Request, Duration::from_secs(1))
                .await
                .unwrap();
            Pause().await;
        }
        // The process that holds a key goes away in the middle.
        let Key = Request::Send(ArmillaryHid::Keys::Chord("K").unwrap());
        Hand.Exchange(&Key, Duration::from_secs(1)).await.unwrap();
        Hand.Child.kill().await.unwrap();
        tokio::time::sleep(Duration::from_secs(1)).await;
        let mut Hand = Start().await.unwrap();
        let Key = Request::Send(ArmillaryHid::Keys::Chord("M").unwrap());
        Hand.Exchange(&Key, Duration::from_secs(1)).await.unwrap();
        // And here the client itself ends with a key held.
        let Told = format!("{Agreed:?} copied {Copied} letters {}\n", AnyLetter());
        std::fs::write(std::env::temp_dir().join("input.txt"), Told).unwrap();
        std::mem::forget(Hand);
    }
    /// Needs somebody who stops the session within half a minute.
    #[test]
    #[ignore = "operates the desktop of a test machine"]
    fn LiveStop() {
        assert!(Ask());
        let Desk = Enter().unwrap();
        let Start = Instant::now();
        while !Desk.Ended() {
            assert!(Start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_secs(3));
        assert!(Enter().is_err() && Withheld());
        assert!(Way().is_err() && !Copy("kept back"));
    }
    /// Needs a program that puts the monitors elsewhere, which
    /// ARMILLARY_REARRANGE names.
    #[test]
    #[ignore = "operates the desktop of a test machine"]
    fn LiveMove() {
        assert!(Ask());
        let Before = Enter().unwrap();
        let Program = std::env::var_os("ARMILLARY_REARRANGE").unwrap();
        assert!(
            std::process::Command::new(Program)
                .status()
                .unwrap()
                .success()
        );
        std::thread::sleep(Duration::from_millis(500));
        let After = Enter().unwrap();
        assert_ne!(Before.Layout, After.Layout);
        for Area in &After.Layout {
            assert!(After.Node(*Area).is_some(), "{Area:?}");
        }
        assert!(matches!(Way(), Ok(Way::Door(_))));
        let Start = Instant::now();
        while !Before.Ended() {
            assert!(
                Start.elapsed() < Duration::from_secs(3),
                "the first is open"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    async fn Copied(Text: &'static str) -> bool {
        tokio::task::spawn_blocking(|| Copy(Text)).await.unwrap()
    }
}
