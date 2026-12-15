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
pub(crate) fn CheckStop(Base: &Path) -> Outcome<()> {
    if !matches!(Base.with_extension("hold").try_exists(), Ok(false)) {
        return Err(Barrier::Protected);
    }
    if !matches!(Base.with_extension("pending").try_exists(), Ok(false)) {
        return Err(Barrier::Pending);
    }
    Ok(())
}

pub(crate) fn Lock(Base: &Path, Suffix: &str) -> Outcome<File> {
    let Lock = crate::Platform::PrivateFile()
        .create(true)
        .truncate(false)
        .read(true)
        .open(Base.with_extension(Suffix))
        .map_err(|_| Barrier::Denied)?;
    Lock.try_lock().map_err(|_| Barrier::Busy)?;
    Ok(Lock)
}

#[derive(Clone, Copy, PartialEq, serde::Serialize)]
pub enum Handoff {
    Pause,
    Takeover,
    Return,
}

pub(crate) async fn ChangeLocked<E: From<Barrier>, F: Future<Output = Result<(), E>>>(
    Base: &Path,
    Action: Handoff,
    Registration: Option<&str>,
    Verify: impl FnOnce() -> F,
) -> Result<(), E> {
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
    } else if !Hold.try_exists().map_err(|_| Barrier::Denied)? {
        return Err(Barrier::Denied.into());
    }
    // The hold fences new work before waiting for any in-flight call.
    let _Idle = tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            match Lock(Base, "lock") {
                Ok(File) => return Ok(File),
                Err(Barrier::Busy) => tokio::time::sleep(Duration::from_millis(75)).await,
                Err(E) => return Err(E),
            }
        }
    })
    .await
    .map_err(|_| Barrier::Busy)??;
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
    std::fs::remove_file(Hold).map_err(|_| Barrier::Denied)?;
    crate::Durable::SyncDirectory(Base.parent().ok_or(Barrier::Denied)?)
        .map_err(|_| Barrier::Denied)?;
    Ok(())
}

pub(crate) struct Permit {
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
            _Lock: Lock,
            Generation,
            Until: Instant::now() + Life,
        })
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
