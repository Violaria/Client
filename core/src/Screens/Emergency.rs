//! A keyboard edge fences all interaction domains in this node's state directory.
//! Only the selected chord bits survive a read. No key events leave this module.
use rustix::event::{PollFd, PollFlags, poll};
use std::os::unix::net::UnixStream;
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, Read},
    os::unix::fs::{FileTypeExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    Keyboards: Vec<PathBuf>,
    Hotkey: String,
}

fn Invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Invalid emergency stop configuration or input stream",
    )
}

struct Chord {
    Groups: Vec<&'static [u16]>,
    Down: BTreeSet<u16>,
}

impl Chord {
    fn Parse(Keys: &str) -> io::Result<Self> {
        let mut Groups: Vec<&'static [u16]> = Vec::new();
        let (Modifiers, Trigger) = Keys.rsplit_once('+').ok_or_else(Invalid)?;
        for Part in Modifiers.split('+') {
            let Pair: &'static [u16] = match Part {
                "Ctrl" => &[29, 97],
                "Shift" => &[42, 54],
                "Alt" => &[56, 100],
                _ => return Err(Invalid()),
            };
            if Groups.contains(&Pair) {
                return Err(Invalid());
            }
            Groups.push(Pair);
        }
        if Groups.len() < 2 {
            return Err(Invalid());
        }
        Groups.push(match Trigger {
            "Esc" => &[1],
            "Pause" => &[119],
            "F10" => &[68],
            "F11" => &[87],
            "F12" => &[88],
            _ => return Err(Invalid()),
        });
        Ok(Self {
            Groups,
            Down: BTreeSet::new(),
        })
    }
    fn Active(&self) -> bool {
        self.Groups
            .iter()
            .all(|Group| Group.iter().any(|Key| self.Down.contains(Key)))
    }
    fn Edge(&mut self, Kind: u16, Code: u16, Value: i32) -> io::Result<bool> {
        if Kind == 0 && Code == 3 {
            return Err(Invalid());
        } // SYN_DROPPED invalidates all held keys.
        if Kind != 1 || !self.Groups.iter().any(|Group| Group.contains(&Code)) {
            return Ok(false);
        }
        let Was = self.Active();
        match Value {
            0 => {
                self.Down.remove(&Code);
            }
            1 | 2 => {
                self.Down.insert(Code);
            }
            _ => return Err(Invalid()),
        }
        Ok(!Was && self.Active())
    }
}

fn Open(Path: &Path) -> io::Result<File> {
    if !Path.is_absolute() || !fs::metadata(Path)?.file_type().is_char_device() {
        return Err(Invalid());
    }
    let File = File::options()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32)
        .open(Path)?;
    if !File.metadata()?.file_type().is_char_device() {
        return Err(Invalid());
    }
    Ok(File)
}
const HeaderBytes: usize = 2 * size_of::<usize>();
fn Event(Keys: &mut Chord, mut Input: impl Read) -> io::Result<bool> {
    // Linux input_event ends with type, code and value following two native longs.
    let mut Event = [0u8; HeaderBytes + 8];
    if Input.read(&mut Event)? != Event.len() {
        return Err(Invalid());
    }
    let [A, B, C, D, E, F, G, H] = Event[HeaderBytes..] else {
        return Err(Invalid());
    };
    Keys.Edge(
        u16::from_ne_bytes([A, B]),
        u16::from_ne_bytes([C, D]),
        i32::from_ne_bytes([E, F, G, H]),
    )
}

fn Listen(
    State: &Path,
    Readers: &[File],
    Keys: &mut [Chord],
    Shutdown: UnixStream,
) -> io::Result<()> {
    // An infinite kernel wait wakes on key events, device removal or connector shutdown.
    let mut Sources = vec![PollFd::new(&Shutdown, PollFlags::IN)];
    Sources.extend(Readers.iter().map(|F| PollFd::new(F, PollFlags::IN)));
    loop {
        match poll(&mut Sources, None) {
            Ok(_) => {}
            Err(rustix::io::Errno::INTR) => continue,
            Err(E) => return Err(E.into()),
        }
        if !Sources[0].revents().is_empty() {
            return Ok(());
        }
        for (I, Source) in Sources[1..].iter().enumerate() {
            if Source.revents().is_empty() {
                continue;
            }
            if Source.revents() != PollFlags::IN {
                return Err(Invalid());
            }
            if Event(&mut Keys[I], &Readers[I])? {
                Stop(State)?;
            }
        }
    }
}

fn Stop(State: &Path) -> io::Result<()> {
    crate::Durable::ReplaceFile(
        &State.join("screen-stop.epoch"),
        uuid::Uuid::new_v4().to_string().as_bytes(),
    )
}
pub(crate) async fn Monitor(State: &Path) -> io::Result<()> {
    let Bytes = match fs::read(State.join("screen-stop.json")) {
        Ok(B) => B,
        Err(E) if E.kind() == io::ErrorKind::NotFound => return std::future::pending().await,
        Err(E) => return Err(E),
    };
    let Settings: Settings = serde_json::from_slice(&Bytes).map_err(|_| Invalid())?;
    if Settings.Keyboards.is_empty() || Settings.Keyboards.len() > 16 {
        return Err(Invalid());
    }
    let mut Readers = Vec::new();
    let mut Keys = Vec::new();
    for Path in Settings.Keyboards {
        Readers.push(Open(&Path)?);
        Keys.push(Chord::Parse(&Settings.Hotkey)?);
    }
    let (_Lifetime, Shutdown) = UnixStream::pair()?;
    let Home = State.to_owned();
    let Result =
        tokio::task::spawn_blocking(move || Listen(&Home, &Readers, &mut Keys, Shutdown)).await;
    Stop(State)?;
    Result.map_err(io::Error::other)?
}

#[cfg(test)]
pub(crate) mod Tests {
    use super::*;
    use crate::Interaction::{Barrier, ChangeLocked, Handoff, Interrupted};
    #[test]
    fn OnlyConfiguredChordEdgesStop() {
        for Bad in ["", "Shift+Esc", "Alt+Alt+F12", "Alt+Shift+x"] {
            assert!(Chord::Parse(Bad).is_err());
        }
        let mut Chord = Chord::Parse("Ctrl+Shift+F12").unwrap();
        for Key in [97, 42, 54, 3, 68] {
            assert!(!Chord.Edge(1, Key, 1).unwrap());
        }
        assert!(Chord.Edge(1, 88, 1).unwrap());
        assert!(!Chord.Edge(1, 88, 2).unwrap());
        assert!(!Chord.Edge(1, 42, 0).unwrap());
        assert!(!Chord.Edge(1, 88, 0).unwrap());
        assert!(Chord.Edge(1, 88, 1).unwrap());
        assert!(Chord.Edge(0, 3, 0).is_err());
    }

    #[test]
    fn EventStreamStopsAndShutsDownOnLoss() {
        let Temp = tempfile::tempdir().unwrap();
        SendChord(Temp.path());
    }

    pub(crate) fn SendChord(State: &Path) {
        let (mut Write, Read) = UnixStream::pair().unwrap();
        let (_Guard, Shutdown) = UnixStream::pair().unwrap();
        let mut Chord = Chord::Parse("Ctrl+Alt+Pause").unwrap();
        assert!(Event(&mut Chord, &[0u8; 4][..]).is_err());
        for Code in [29u16, 56, 119] {
            use std::io::Write;
            let mut Record = vec![0u8; HeaderBytes];
            Record.extend(1u16.to_ne_bytes());
            Record.extend(Code.to_ne_bytes());
            Record.extend(1i32.to_ne_bytes());
            Write.write_all(&Record).unwrap();
        }
        Write.shutdown(std::net::Shutdown::Write).unwrap();
        let File = File::from(std::os::fd::OwnedFd::from(Read));
        assert!(Listen(State, &[File], &mut [Chord], Shutdown).is_err());
        assert!(Interrupted(&State.join("screen")));
    }
    #[tokio::test]
    async fn EveryDomainNeedsItsOwnFreshReturn() {
        let Temp = tempfile::tempdir().unwrap();
        let State = Temp.path();
        let A = State.join("a");
        let B = State.join("b");
        Stop(State).unwrap();
        assert!(Interrupted(&A) && Interrupted(&B));
        ChangeLocked(&A, Handoff::Return, None, || async { Ok::<_, Barrier>(()) })
            .await
            .unwrap();
        assert!(!Interrupted(&A) && Interrupted(&B));
        ChangeLocked(&B, Handoff::Return, None, || async {
            Stop(State).unwrap();
            Ok::<_, Barrier>(())
        })
        .await
        .unwrap();
        assert!(Interrupted(&A) && Interrupted(&B));
    }
}
