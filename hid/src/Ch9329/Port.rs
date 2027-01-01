//! Linux serial transport. Enumeration never opens a tty or transmits a probe.
use super::*;
use rustix::{
    event::{PollFd, PollFlags, poll},
    fs::OFlags,
    termios::{self, ControlModes, OptionalActions},
};
use std::{
    fs::{self, File},
    os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::Instant,
};

fn Directory() -> PathBuf {
    Path::new("/dev").join("serial").join("by-id")
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Endpoint {
    pub Port: String,
    pub Generation: u64,
    pub Baud: u32,
    pub Address: u8,
}

// Only suggest matching USB bridges. A match alone never establishes that
// the peripheral on the other end speaks this protocol.
fn Candidate(Path: &Path) -> Option<u64> {
    let Resolved = Path.canonicalize().ok()?;
    let Info = Resolved.metadata().ok()?;
    if !Info.file_type().is_char_device() {
        return None;
    }
    let Entry = Path::new("/sys/class/tty")
        .join(Resolved.file_name()?)
        .join("device")
        .canonicalize()
        .ok()?;
    let Parent = Entry
        .ancestors()
        .find(|Dir| Dir.join("idVendor").is_file())?;
    let Read = |Field| fs::read_to_string(Parent.join(Field)).ok();
    if Read("idVendor")?.trim() != "1a86"
        || !matches!(
            Read("idProduct")?.trim(),
            "7523" | "5523" | "55d3" | "55d4" | "55d5" | "55d9" | "55e7" | "55e8"
        )
    {
        return None;
    }
    Some(Info.ino())
}

pub fn Candidates() -> Result<Vec<Endpoint>> {
    let Directory = match fs::read_dir(Directory()) {
        Err(Reason) if Reason.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Other => Other?,
    };
    Ok(Directory
        .filter_map(|Item| {
            let Entry = Item.ok()?;
            Some(Endpoint {
                Port: Entry.file_name().into_string().ok()?,
                Generation: Candidate(&Entry.path())?,
                Baud: DefaultBaud,
                Address: 0,
            })
        })
        .collect())
}

pub struct Serial {
    File: File,
    Deadline: Instant,
}
impl Endpoint {
    pub fn Open(&self) -> Result<Module<Serial>> {
        if Path::new(&self.Port).file_name() != Some(self.Port.as_ref())
            || !matches!(self.Baud, DefaultBaud | FastBaud)
            || self.Address == 0xff
        {
            return Err(Invalid());
        }
        let Path = Directory().join(&self.Port);
        if Candidate(&Path) != Some(self.Generation) {
            return Err(ErrorKind::NotConnected.into());
        }
        let File = File::options()
            .read(true)
            .write(true)
            .custom_flags((OFlags::NOCTTY | OFlags::NONBLOCK).bits() as i32)
            .open(Path)?;
        if File.metadata()?.ino() != self.Generation {
            return Err(ErrorKind::NotConnected.into());
        }
        File.try_lock()?;
        termios::ioctl_tiocexcl(&File)?;
        let Line = Serial {
            File,
            Deadline: Instant::now(),
        };
        let mut Settings = termios::tcgetattr(&Line.File)?;
        Settings.make_raw();
        Settings
            .control_modes
            .remove(ControlModes::CRTSCTS | ControlModes::CSTOPB);
        Settings
            .control_modes
            .insert(ControlModes::CLOCAL | ControlModes::CREAD);
        Settings.set_speed(self.Baud)?;
        termios::tcsetattr(&Line.File, OptionalActions::Flush, &Settings)?;
        Module::New(Line, self.Address)
    }
}
impl Drop for Serial {
    fn drop(&mut self) {
        let _ = termios::ioctl_tiocnxcl(&self.File);
    }
}

impl Serial {
    fn Wait(&self, Events: PollFlags) -> Result<()> {
        let mut Watch = [PollFd::new(&self.File, Events)];
        let Remaining = self.Deadline.saturating_duration_since(Instant::now());
        let Timeout = Remaining.try_into().map_err(|_| Invalid())?;
        if Remaining.is_zero() || poll(&mut Watch, Some(&Timeout))? == 0 {
            return Err(ErrorKind::TimedOut.into());
        }
        if Watch[0].revents() != Events {
            return Err(ErrorKind::NotConnected.into());
        }
        Ok(())
    }
}
impl Read for Serial {
    fn read(&mut self, Data: &mut [u8]) -> Result<usize> {
        self.Wait(PollFlags::IN)?;
        self.File.read(Data)
    }
}
impl Write for Serial {
    fn write(&mut self, Data: &[u8]) -> Result<usize> {
        self.Deadline = Instant::now() + Duration::from_millis(500);
        self.Wait(PollFlags::OUT)?;
        self.File.write(Data)
    }
    fn flush(&mut self) -> Result<()> {
        self.File.flush()
    }
}
