//! Execution-side barriers for stateful environments. The adapter chooses the
//! interference domain and verifies that the observed page has not changed.
use std::{collections::HashMap, fs::File, path::Path, time::Duration};
use tokio::time::Instant;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Barrier {
    Busy,
    Denied,
    Protected,
    Pending,
    Stale,
}
type Outcome<T> = Result<T, Barrier>;
// Returning one domain acknowledges only the stop in force before verification.
// A second stop during handoff therefore always wins, even across process restarts.
pub(crate) fn StopEpoch(Base: &Path) -> Outcome<Option<String>> {
    let File = Base.with_file_name("screen-stop.epoch");
    match std::fs::read_to_string(File) {
        Ok(Id) if Uuid::parse_str(&Id).is_ok() => Ok(Some(Id)),
        Err(E) if E.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => Err(Barrier::Denied),
    }
}
pub(crate) fn Interrupted(Base: &Path) -> bool {
    match StopEpoch(Base) {
        Err(_) => return true,
        Ok(Some(Id))
            if !std::fs::read_to_string(Base.with_extension("resumed"))
                .is_ok_and(|Ack| Ack == Id) =>
        {
            return true;
        }
        _ => {}
    }
    !matches!(Base.with_extension("hold").try_exists(), Ok(false))
}
pub(crate) fn CheckStop(Base: &Path) -> Outcome<()> {
    if Interrupted(Base) {
        return Err(Barrier::Protected);
    }
    if !matches!(Base.with_extension("pending").try_exists(), Ok(false)) {
        return Err(Barrier::Pending);
    }
    Ok(())
}

fn LockFile(Base: &Path, Suffix: &str) -> Outcome<File> {
    crate::Platform::PrivateFile()
        .create(true)
        .truncate(false)
        .read(true)
        .open(Base.with_extension(Suffix))
        .map_err(|_| Barrier::Denied)
}

pub(crate) fn Lock(Base: &Path, Suffix: &str) -> Outcome<File> {
    let Lock = LockFile(Base, Suffix)?;
    // A process being started shares every open lock until its program loads,
    // so a lock just released can look held for a moment.
    for Attempt in 0..=10 {
        match Lock.try_lock() {
            Ok(()) => return Ok(Lock),
            Err(std::fs::TryLockError::Error(_)) => return Err(Barrier::Denied),
            Err(std::fs::TryLockError::WouldBlock) if Attempt < 10 => {
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(std::fs::TryLockError::WouldBlock) => {}
        }
    }
    Err(Barrier::Busy)
}

#[derive(Clone, Copy, PartialEq, serde::Serialize)]
pub enum Handoff {
    Pause,
    Takeover,
    Return,
}

pub(crate) async fn WaitIdle(Base: &Path) -> Outcome<File> {
    // Keep one descriptor across retries. Reopening it on every event would
    // generate our own close notifications while another owner still holds it.
    let Lock = LockFile(Base, "lock")?;
    let Acquire = |Lock: &File, _: &Path| match Lock.try_lock() {
        Ok(()) => Ok(true),
        Err(std::fs::TryLockError::WouldBlock) => Ok(false),
        Err(std::fs::TryLockError::Error(Error)) => Err(Error),
    };
    tokio::time::timeout(Duration::from_secs(8), Until(Base, Lock, Acquire))
        .await
        .map_err(|_| Barrier::Busy)?
        .map_err(|_| Barrier::Denied)
}

pub(crate) async fn ChangeLocked<E: From<Barrier>, F: Future<Output = Result<(), E>>>(
    Base: &Path,
    Action: Handoff,
    Registration: Option<&str>,
    Verify: impl FnOnce() -> F,
) -> Result<(), E> {
    let Stop = StopEpoch(Base)?;
    let Hold = Base.with_extension("hold");
    let Mark = |State: &str| {
        let Value = match Registration {
            None => State.to_string(),
            Some(Id) => format!("{Id}:{State}:{}", Uuid::new_v4()),
        };
        crate::Durable::ReplaceFile(&Hold, Value.as_bytes()).map_err(|_| Barrier::Denied)
    };
    if Action != Handoff::Return {
        if !(Registration.is_some()
            && Action == Handoff::Takeover
            && Hold.try_exists().map_err(|_| Barrier::Denied)?)
        {
            Mark("Pause")?;
        }
        if Action == Handoff::Pause {
            return Ok(());
        }
    } else if !Interrupted(Base) {
        return Err(Barrier::Denied.into());
    }
    // The hold fences new work before waiting for any in-flight call.
    let _Idle = WaitIdle(Base).await?;
    if !matches!(Base.with_extension("pending").try_exists(), Ok(false)) {
        return Err(Barrier::Pending.into());
    }
    Verify().await?;
    if Action == Handoff::Takeover {
        Mark("Human")?;
        return Ok(());
    }
    // All old connection IDs are invalid even if a delayed Acquire arrives.
    crate::Durable::ReplaceFile(
        &Base.with_extension("epoch"),
        Uuid::new_v4().to_string().as_bytes(),
    )
    .map_err(|_| Barrier::Denied)?;
    if Hold.try_exists().map_err(|_| Barrier::Denied)? {
        std::fs::remove_file(Hold).map_err(|_| Barrier::Denied)?;
    }
    if let Some(Id) = Stop {
        crate::Durable::ReplaceFile(&Base.with_extension("resumed"), Id.as_bytes())
            .map_err(|_| Barrier::Denied)?;
    }
    crate::Durable::SyncDirectory(Base.parent().ok_or(Barrier::Denied)?)
        .map_err(|_| Barrier::Denied)?;
    Ok(())
}

// One cancellation notification per physical lease. The holder and the
// input helper keep separate lock descriptors, but observe the same stop.
type Stop = tokio::sync::watch::Receiver<()>;

#[cfg(target_os = "linux")]
async fn Until<State: Send + 'static>(
    Base: &Path,
    Value: State,
    Ready: fn(&State, &Path) -> std::io::Result<bool>,
) -> std::io::Result<State> {
    use rustix::fs::inotify::{self, CreateFlags as Create, WatchFlags as Watch};
    let Fd = inotify::init(Create::CLOEXEC | Create::NONBLOCK)?;
    let Parent = Base.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    inotify::add_watch(
        &Fd,
        Parent,
        Watch::CREATE | Watch::MOVED_TO | Watch::DELETE | Watch::CLOSE_WRITE,
    )?;
    use rustix::event::{PollFd, PollFlags, poll};
    use std::os::unix::net::UnixStream;
    let (Shutdown, Reader) = UnixStream::pair()?;
    let Root = Base.to_owned();
    let Watch = tokio::task::spawn_blocking(move || -> std::io::Result<State> {
        // Dropping the async subscriber closes the socket and wakes poll.
        let mut Events = [
            PollFd::new(&Fd, PollFlags::IN),
            PollFd::new(&Reader, PollFlags::IN),
        ];
        // A closing file is announced just before its lock is let go, so what an
        // event is about may come true a moment later, without another event.
        let Moment = Duration::from_millis(10).try_into().ok();
        let mut Again = None;
        while !Ready(&Value, &Root)? {
            if poll(&mut Events, Again.take())? == 0 {
                continue;
            }
            Again = Moment.as_ref();
            if !Events[1].revents().is_empty() || Events[0].revents() != PollFlags::IN {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            rustix::io::read(&Fd, &mut [0u8; 4096])?;
        }
        Ok(Value)
    });
    let Result = Watch.await?;
    drop(Shutdown);
    Result
}

#[cfg(not(target_os = "linux"))]
async fn Until<State: Send + 'static>(
    Base: &Path,
    Value: State,
    Ready: fn(&State, &Path) -> std::io::Result<bool>,
) -> std::io::Result<State> {
    while !Ready(&Value, Base)? {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Ok(Value)
}
pub(crate) struct Permit {
    Stop: std::sync::OnceLock<Stop>,
    _Lock: File,
    pub Generation: u64,
    pub Until: Instant,
}
impl Permit {
    pub fn Acquire(Base: &Path, Life: Duration) -> Outcome<Self> {
        let Lock = Lock(Base, "lock")?;
        CheckStop(Base)?;
        let Seq = Base.with_extension("generation");
        let Prior: u64 = match std::fs::read_to_string(&Seq) {
            Ok(Text) => Text.parse().map_err(|_| Barrier::Denied)?,
            Err(Error) if Error.kind() == std::io::ErrorKind::NotFound => 0,
            Err(_) => return Err(Barrier::Denied),
        };
        let Generation = Prior
            .checked_add(1)
            .filter(|G| *G <= 9007199254740991)
            .ok_or(Barrier::Denied)?;
        crate::Durable::ReplaceFile(&Seq, Generation.to_string().as_bytes())
            .map_err(|_| Barrier::Denied)?;

        Ok(Self {
            Stop: std::sync::OnceLock::new(),
            _Lock: Lock,
            Generation,
            Until: Instant::now() + Life,
        })
    }
    pub(crate) fn Subscribe(&self, Base: &Path) -> Stop {
        self.Stop
            .get_or_init(|| {
                let (Tx, Rx) = tokio::sync::watch::channel(());
                let Root = Base.to_owned();
                tokio::spawn(async move {
                    // Closing the channel signals both a stop and any watcher failure.
                    tokio::select! { _=Tx.closed()=>{}, _=Until(&Root, (), |_, Path| Ok(Interrupted(Path)))=>{} }
                });
                Rx
            })
            .clone()
    }
    pub(crate) fn Retain(&self) -> std::io::Result<File> {
        self._Lock.try_clone()
    }
    pub fn Valid(&self) -> bool {
        self.Until > Instant::now()
    }
}
pub(crate) struct Observation {
    pub Id: String,
    pub Revision: String,
    pub Until: Instant,
    pub Targets: HashMap<String, u64>,
}
impl Observation {
    pub fn New(Revision: String) -> Self {
        Self {
            Id: Uuid::new_v4().to_string(),
            Revision,
            Until: Instant::now() + Duration::from_secs(30),
            Targets: HashMap::new(),
        }
    }
    pub fn Bind(&mut self, Index: u64, Enabled: bool) -> String {
        let Id = Uuid::new_v4().to_string();
        if Enabled {
            self.Targets.insert(Id.clone(), Index);
        }
        Id
    }
    pub fn Matches(&self, Id: Option<&str>) -> bool {
        self.Until > Instant::now() && Some(self.Id.as_str()) == Id
    }
    pub fn Target(&self, Id: &str) -> Outcome<u64> {
        self.Targets.get(Id).copied().ok_or(Barrier::Stale)
    }
}

// Dropping this object on timeout, cancellation or disconnect leaves the
// pending marker intact. Only a definite outcome can remove it.
pub(crate) struct Pending(std::path::PathBuf);
impl Pending {
    pub fn Begin(Base: &Path, Id: &str) -> Outcome<Self> {
        let Path = Base.with_extension("pending");
        if Path.try_exists().map_err(|_| Barrier::Denied)? {
            return Err(Barrier::Pending);
        }
        crate::Durable::ReplaceFile(&Path, Id.as_bytes()).map_err(|_| Barrier::Denied)?;
        Ok(Self(Path))
    }
    pub fn Finish(self) -> Outcome<()> {
        std::fs::remove_file(&self.0).map_err(|_| Barrier::Pending)?;
        crate::Durable::SyncDirectory(self.0.parent().ok_or(Barrier::Pending)?)
            .map_err(|_| Barrier::Pending)
    }
}

#[cfg(test)]
mod Tests {
    use super::*;

    #[tokio::test]
    async fn OnlyTheLastLeaseDescriptorReleasesTheWaiter() {
        let Home = tempfile::tempdir().unwrap();
        let Base = Home.path().join("context");
        let Held = Permit::Acquire(&Base, Duration::from_secs(10)).unwrap();
        let Worker = Held.Retain().unwrap();
        let Waiting = WaitIdle(&Base);
        tokio::pin!(Waiting);
        let Brief = Duration::from_millis(15);
        assert!(tokio::time::timeout(Brief, &mut Waiting).await.is_err());
        std::fs::write(Base.with_extension("unrelated"), []).unwrap();
        drop(Held);
        assert!(tokio::time::timeout(Brief, &mut Waiting).await.is_err());
        drop(Worker);
        let Released = Waiting.await.unwrap();
        assert!(Lock(&Base, "lock").is_err());
        drop(Released);
        assert!(WaitIdle(&Base).await.is_ok());
    }

    #[test]
    fn DroppedEffectSurvivesRestartAndBlocksTheNextGeneration() {
        let Home = tempfile::tempdir().unwrap();
        let Base = Home.path().join("context");
        let Held = Permit::Acquire(&Base, Duration::from_secs(10)).unwrap();
        assert_eq!(
            Permit::Acquire(&Base, Duration::from_secs(10)).err(),
            Some(Barrier::Busy)
        );
        drop(Pending::Begin(&Base, "one").unwrap());
        drop(Held);
        assert_eq!(
            Permit::Acquire(&Base, Duration::from_secs(10)).err(),
            Some(Barrier::Pending)
        );
        assert_eq!(Pending::Begin(&Base, "two").err(), Some(Barrier::Pending));
        assert_eq!(
            std::fs::read_to_string(Base.with_extension("pending")).unwrap(),
            "one"
        );
    }

    #[test]
    fn ObservationsExpireAndTargetsNeverCarryOver() {
        let mut First = Observation::New("same".into());
        let Second = Observation::New("same".into());
        let Enabled = First.Bind(0, true);
        let Disabled = First.Bind(1, false);
        assert_eq!(First.Target(&Enabled), Ok(0));
        assert_eq!(Second.Target(&Enabled), Err(Barrier::Stale));
        assert_eq!(First.Target(&Disabled), Err(Barrier::Stale));
        assert!(!Second.Matches(Some(&First.Id)));
        First.Until = Instant::now();
        assert!(!First.Matches(Some(&First.Id)));
    }
}
