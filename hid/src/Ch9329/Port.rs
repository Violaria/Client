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

/// The link with this name, by serial number or by USB port.
fn Located(Name: &str) -> Option<PathBuf> {
    ["by-id", "by-path"]
        .map(|Folder| Path::new("/dev/serial").join(Folder).join(Name))
        .into_iter()
        .find(|Link| Link.exists())
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Endpoint {
    pub Port: String,
    pub Generation: u64,
    pub Baud: u32,
    pub Address: u8,
}

/// A USB serial port. Neither kind establishes that the peripheral on the
/// other end speaks this protocol.
pub struct Bridge {
    pub Port: Endpoint,
    /// The maker of this module also made the bridge. A person may have wired
    /// the module to another one; nothing is sent there until they say so.
    pub Known: bool,
    pub Product: String,
}
impl Bridge {
    pub fn At(Link: &Path) -> Option<Self> {
        let Resolved = Link.canonicalize().ok()?;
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
        let Known = Read("idVendor")?.trim() == "1a86"
            && matches!(
                Read("idProduct")?.trim(),
                "7523" | "5523" | "55d3" | "55d4" | "55d5" | "55d9" | "55e7" | "55e8"
            );
        Some(Self {
            Port: Endpoint {
                Port: Link.file_name()?.to_str()?.to_owned(),
                Generation: Info.ino(),
                Baud: DefaultBaud,
                Address: 0,
            },
            Known,
            Product: Read("product").map_or_else(String::new, |Text| Text.trim().to_owned()),
        })
    }
}

impl Endpoint {
    /// Asks the module at each rate it can be set to. Only queries are sent.
    pub fn Detect(mut self) -> Result<(Self, Information)> {
        let mut Result = Err(ErrorKind::NotConnected.into());
        for Baud in [FastBaud, DefaultBaud] {
            self.Baud = Baud;
            let mut Module = self.Open()?;
            Result = Module.VerifyTransport(Baud).and_then(|()| Module.Inspect());
            if Result.is_ok() {
                break;
            }
        }
        Result.map(|Info| (self, Info))
    }
}

pub struct Serial {
    File: File,
    Deadline: Instant,
}
/// How long one user of the module waits for another that only asks it
/// something. Several pages and programs may ask at the same time.
const Patience: Duration = Duration::from_millis(400);
impl Endpoint {
    pub fn Open(&self) -> Result<Module<Serial>> {
        let Start = Instant::now();
        loop {
            match self.Take() {
                Err(Cause)
                    if matches!(
                        Cause.kind(),
                        ErrorKind::ResourceBusy | ErrorKind::WouldBlock
                    ) && Start.elapsed() < Patience =>
                {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Taken => return Taken,
            }
        }
    }
    fn Take(&self) -> Result<Module<Serial>> {
        if Path::new(&self.Port).file_name() != Some(self.Port.as_ref())
            || !matches!(self.Baud, DefaultBaud | FastBaud)
            || self.Address == 0xff
        {
            return Err(Invalid());
        }
        let Path = Located(&self.Port).ok_or(ErrorKind::NotConnected)?;
        if Bridge::At(&Path).is_none_or(|Bridge| Bridge.Port.Generation != self.Generation) {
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
