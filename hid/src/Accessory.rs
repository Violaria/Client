//! AOA uses endpoint zero. Never claim the ADB interface, switch the USB
//! configuration or move a release to a replacement connection.
use super::*;

const Register: u8 = 54;
const Unregister: u8 = 55;
const Descriptor: u8 = 56;
const Event: u8 = 57;
const FirstId: u16 = 0x4160;
const Chunk: usize = 64;
pub trait Transport {
    fn Write(&mut self, Request: u8, Id: u16, Offset: u16, Data: &[u8]) -> Result<()>;
}

/// Reserved device IDs belong exclusively to this receiver's lease. A prior
/// owner may have died after registration, before it could acknowledge it.
pub fn Recover(Link: &mut impl Transport) -> Result<()> {
    let mut Result = Ok(());
    for Part in Device::All {
        let Id = FirstId + Part.Index() as u16;
        let (_, Data, _) = Part.Empty().Encode()?;
        let Neutral = Link.Write(Event, Id, 0, &Data);
        let Removed = Link.Write(Unregister, Id, 0, &[]);
        // Only a pair of explicit endpoint stalls indicates an absent ID.
        // A failed release is safe only when removal was acknowledged.
        if let Err(E) = Removed
            && !(E.kind() == ErrorKind::NotFound
                && Neutral.is_err_and(|N| N.kind() == ErrorKind::NotFound))
        {
            Result = Result.and(Err(E));
        }
    }
    Result
}

pub struct Session<T: Transport> {
    Link: T,
    Active: [bool; 4],
    Pressed: Presses,
    Closed: Option<bool>,
    Failed: bool,
}

impl<T: Transport> Session<T> {
    pub fn Start(Link: T) -> Result<Self> {
        let mut Owner = Self {
            Link,
            Active: [false; 4],
            Pressed: Presses::default(),
            Closed: None,
            Failed: false,
        };
        for Part in Device::All {
            let Id = FirstId + Part.Index() as u16;
            let Bytes = Descriptors::For(Part);
            Owner.Link.Write(Register, Id, Bytes.len() as u16, &[])?;
            Owner.Active[Part.Index()] = true;
            for (Index, Data) in Bytes.chunks(Chunk).enumerate() {
                Owner
                    .Link
                    .Write(Descriptor, Id, (Index * Chunk) as u16, Data)?;
            }
        }
        Ok(Owner)
    }
    pub fn Neutral(&mut self) -> Result<()> {
        if self.Failed {
            return Err(ErrorKind::BrokenPipe.into());
        }
        // Some receivers process descriptors asynchronously. Retry only a
        // neutral report rejected before registration, never a user action.
        let Until = std::time::Instant::now() + Duration::from_millis(500);
        for Device in Device::All {
            loop {
                match self.Write(Device.Empty()) {
                    Err(E)
                        if E.kind() == ErrorKind::NotFound && std::time::Instant::now() < Until =>
                    {
                        std::thread::sleep(Duration::from_millis(20));
                        self.Failed = false;
                    }
                    Result => {
                        Result?;
                        break;
                    }
                }
            }
        }
        Ok(())
    }
    pub fn Close(&mut self) -> Result<()> {
        if let Some(Confirmed) = self.Closed {
            return if Confirmed {
                Ok(())
            } else {
                Err(ErrorKind::BrokenPipe.into())
            };
        }
        self.Failed = true;
        let mut Status = self.Release();
        for Part in Device::All.into_iter().rev() {
            let Index = Part.Index();
            if self.Active[Index] {
                self.Active[Index] = false;
                Status = Status.and(self.Link.Write(Unregister, FirstId + Index as u16, 0, &[]));
            }
        }
        self.Closed = Some(Status.is_ok());
        if Status.is_ok() {
            self.Pressed = Presses::default();
        }
        Status
    }
    fn Write(&mut self, Report: Report) -> Result<()> {
        let (Part, Data, Held) = Report.Encode()?;
        let Index = Part.Index();
        // A lost acknowledgement may mean a press reached the phone.
        if Held {
            self.Pressed.Record(Part, Report, true);
        }
        self.Link
            .Write(Event, FirstId + Index as u16, 0, &Data)
            .inspect_err(|_| self.Failed = true)?;
        self.Pressed.Record(Part, Report, Held);
        Ok(())
    }
}

impl<T: Transport> Output for Session<T> {
    fn Send(&mut self, Report: Report) -> Result<()> {
        if self.Failed {
            return Err(ErrorKind::BrokenPipe.into());
        }
        self.Write(Report)
    }
    fn Status(&self) -> Status {
        let (Connection, Receiver) = match self.Closed {
            Some(true) => (Connection::Closed, Receiver::Detached),
            Some(false) => (Connection::Closed, Receiver::Unknown),
            None if self.Failed => (Connection::Uncertain, Receiver::Unknown),
            None => (Connection::Ready, Receiver::Registered),
        };
        Status {
            Connection,
            Receiver,
        }
    }
    fn Pressed(&self, Part: Device) -> Option<Report> {
        self.Pressed.0[Part.Index()]
    }
    fn Close(&mut self) -> Result<()> {
        Self::Close(self)
    }
    fn ReleaseDevice(&mut self, Part: Device) -> Result<()> {
        if self.Held(Part) {
            if !self.Active[Part.Index()] {
                return Err(ErrorKind::BrokenPipe.into());
            }
            self.Write(Part.Empty())?;
        }
        Ok(())
    }
}
impl<T: Transport> Drop for Session<T> {
    fn drop(&mut self) {
        if self.Closed.is_none() && self.Close().is_err() {
            // The helper must not acknowledge a clean shutdown after failed teardown.
            Failure();
        }
    }
}
fn Failure() {
    use std::io::Write;
    if std::io::stderr()
        .write_all(b"HID teardown unconfirmed\n")
        .is_err()
    {
        // The supervising process can still observe the missing acknowledgement.
    }
}

#[cfg(all(target_os = "linux", feature = "usb"))]
pub mod Usb {
    use super::*;
    use rusb::{DeviceHandle, GlobalContext};
    use std::time::Duration;
    const Transfer: Duration = Duration::from_millis(90);
    const GetProtocol: u8 = 51;
    pub struct Handle(DeviceHandle<GlobalContext>);
    impl Handle {
        pub fn Reset(&mut self) -> Result<()> {
            self.0.reset().map_err(Error::other)
        }
        pub fn Open(Bus: u8, Address: u8, Serial: &str) -> Result<Self> {
            if Serial.is_empty() {
                return Err(Invalid());
            }
            let Device = rusb::devices()
                .map_err(Error::other)?
                .iter()
                .find(|D| D.bus_number() == Bus && D.address() == Address)
                .ok_or(ErrorKind::NotFound)?;
            let DeviceInfo = Device.device_descriptor().map_err(Error::other)?;
            let Link = Device.open().map_err(Error::other)?;
            if Link
                .read_serial_number_string_ascii(&DeviceInfo)
                .map_err(Error::other)?
                != Serial
            {
                return Err(ErrorKind::PermissionDenied.into());
            }
            let mut Protocol = [0u8; 2];
            let Size = Link
                .read_control(0xc0, GetProtocol, 0, 0, &mut Protocol, Transfer)
                .map_err(Error::other)?;
            if Size != 2 || u16::from_le_bytes(Protocol) < 2 {
                return Err(ErrorKind::Unsupported.into());
            }
            Ok(Self(Link))
        }
    }
    impl Transport for Handle {
        fn Write(&mut self, Request: u8, Id: u16, Offset: u16, Data: &[u8]) -> Result<()> {
            let Sent = self
                .0
                .write_control(0x40, Request, Id, Offset, Data, Transfer)
                .map_err(|E| match E {
                    rusb::Error::Pipe => ErrorKind::NotFound.into(),
                    rusb::Error::NoDevice => ErrorKind::NotConnected.into(),
                    rusb::Error::Timeout => ErrorKind::TimedOut.into(),
                    E => Error::other(E),
                })?;
            if Sent != Data.len() {
                return Err(ErrorKind::WriteZero.into());
            }
            Ok(())
        }
    }
}
