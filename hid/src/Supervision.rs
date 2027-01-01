//! One private runtime directory per helper. ExecStopPost runs after the
//! worker is gone and can only recover the receiver recorded before startup.
use crate::Owner::Destination;
use ArmillaryHid::{Accessory::Usb::Handle, Target};
use std::{
    fs::File,
    io::{self, ErrorKind, Write},
    os::linux::net::SocketAddrExt,
    os::unix::{
        fs::{MetadataExt, OpenOptionsExt},
        net::{SocketAddr, UnixDatagram},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::Command,
};

pub fn Launch(Ms: &str) -> io::Result<()> {
    ArmillaryHid::Watchdog(Ms)?;
    let Program = std::env::current_exe()?;
    let Path = Program.to_str().ok_or(ErrorKind::InvalidInput)?;
    if !Path
        .bytes()
        .all(|B| B.is_ascii_alphanumeric() || b"/._-".contains(&B))
    {
        return Err(ErrorKind::InvalidInput.into());
    }
    let mut Runner = Command::new("systemd-run");
    Runner.args([
        "--user",
        "--quiet",
        "--pipe",
        "--wait",
        "--collect",
        "--property=UMask=0077",
        "--property=RuntimeDirectoryMode=0700",
        "--property=TimeoutStopSec=3s",
        "--property=NoNewPrivileges=yes",
    ]);
    Runner.arg(format!(
        "--property=RuntimeDirectory=armillary-owner-{}",
        std::process::id()
    ));
    Runner.arg(format!("--property=ExecStopPost={Path} --cleanup"));
    Err(Runner.args(["--", Path, "--managed", Ms]).exec())
}

fn Marker() -> io::Result<PathBuf> {
    let Path = PathBuf::from(std::env::var_os("RUNTIME_DIRECTORY").ok_or(ErrorKind::InvalidInput)?);
    if !Path.is_absolute()
        || !Path
            .file_name()
            .is_some_and(|N| N.as_encoded_bytes().starts_with(b"armillary-owner-"))
        || Path.metadata()?.mode() & 0o077 != 0
    {
        return Err(ErrorKind::PermissionDenied.into());
    }
    Ok(Path.join("receiver"))
}

// Some device nodes expose sysfs read-only and deny flock even on a
// directory opened for reading. Reserve the enumerated instance within
// the node's network namespace. No pathname or persistent lock survives a crash.
struct Reservation {
    _Token: UnixDatagram,
    _Entry: File,
    Identity: u64,
}
fn Reserve(Identity: u64) -> io::Result<UnixDatagram> {
    let Label = format!("armillary-receiver-{Identity}");
    UnixDatagram::bind_addr(&SocketAddr::from_abstract_name(Label.as_bytes())?)
}
fn Connection(Target: &Target) -> io::Result<Reservation> {
    for Entry in std::fs::read_dir("/sys/bus/usb/devices")? {
        let Path = Entry?.path();
        let Read = |Key: &str| {
            std::fs::read_to_string(Path.join(Key))
                .ok()
                .map(|S| S.trim().to_owned())
        };
        if Read("busnum").and_then(|V| V.parse().ok()) == Some(Target.Bus)
            && Read("devnum").and_then(|V| V.parse().ok()) == Some(Target.Address)
            && Read("serial").as_ref() == Some(&Target.Serial)
        {
            let File = File::open(&Path)?;
            let Identity = File.metadata()?.ino();
            let Token = Reserve(Identity)?;
            if File.metadata()?.ino() != std::fs::metadata(Path)?.ino() {
                return Err(ErrorKind::NotConnected.into());
            }
            return Ok(Reservation {
                _Token: Token,
                _Entry: File,
                Identity,
            });
        }
    }
    Err(ErrorKind::NotConnected.into())
}

fn Record(Path: &Path, Target: &Destination, Identity: u64) -> io::Result<()> {
    let mut File = File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(Path)?;
    File.write_all(&serde_json::to_vec(&(Target, Identity))?)?;
    File.sync_all()
}
pub struct Guard {
    Path: PathBuf,
    _Connection: Option<Reservation>,
}
impl Guard {
    pub fn Start(Target: &Destination) -> io::Result<Self> {
        let Path = Marker()?;
        let (Link, Identity) = match Target {
            Destination::Usb(Receiver) => {
                let Link = Connection(Receiver)?;
                let Identity = Link.Identity;
                (Some(Link), Identity)
            }
            // The private serial file is already locked for this lifetime.
            Destination::Serial(Endpoint) => (None, Endpoint.Generation),
        };
        Record(&Path, Target, Identity)?;
        Ok(Self {
            Path,
            _Connection: Link,
        })
    }
    pub fn Finish(self) -> io::Result<()> {
        std::fs::remove_file(self.Path)
    }
}
pub fn Cleanup() -> io::Result<()> {
    let Path = Marker()?;
    let Data = match std::fs::read(&Path) {
        Err(E) if E.kind() == ErrorKind::NotFound => return Ok(()),
        Other => Other?,
    };
    let (Target, Identity): (Destination, u64) = serde_json::from_slice(&Data)?;
    match Target {
        Destination::Usb(Receiver) => {
            let Connection = Connection(&Receiver)?;
            if Connection.Identity != Identity {
                return Err(ErrorKind::NotConnected.into());
            }
            let mut Link = Handle::Open(Receiver.Bus, Receiver.Address, &Receiver.Serial)?;
            ArmillaryHid::Accessory::Recover(&mut Link).and(Link.Reset())?;
        }
        Destination::Serial(Endpoint) => {
            if Endpoint.Generation != Identity {
                return Err(ErrorKind::NotConnected.into());
            }
            Endpoint.Open()?.Recover(Endpoint.Baud)?;
        }
    }
    std::fs::remove_file(Path)
}

#[cfg(test)]
mod Tests {
    #[test]
    fn ReceiverReservationReopensOnlyAfterRelease() {
        let Id = u64::from(std::process::id()) << 32;
        let First = super::Reserve(Id).unwrap();
        assert!(super::Reserve(Id).is_err());
        let Other = super::Reserve(Id + 1).unwrap();
        drop(First);
        assert!(super::Reserve(Id).is_ok());
        assert!(super::Reserve(Id + 1).is_err());
        drop(Other);
    }
}
