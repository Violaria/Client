//! Framed serial HID. Only an explicitly selected endpoint may be queried.
//! No retransmission of input, even when the acknowledgement is lost.
use super::*;
use std::io::{Read, Write};

#[cfg(target_os = "linux")]
pub mod Port;
mod Session;
pub use Session::{MaximumPosition, Owner};
#[cfg(test)]
mod Tests;

pub const DefaultBaud: u32 = 9600;
pub const FastBaud: u32 = 115200;

#[derive(Debug, PartialEq, Eq)]
pub struct Information {
    pub Version: u8,
    pub Connected: bool,
    pub NumLock: bool,
    pub CapsLock: bool,
    pub ScrollLock: bool,
}

impl Information {
    fn Decode(Payload: Vec<u8>) -> Result<Self> {
        let [Version, Connected @ 0..=1, Indicators, _, _, _, _, _] =
            <[u8; 8]>::try_from(Payload).map_err(|_| ErrorKind::InvalidData)?
        else {
            return Err(ErrorKind::InvalidData.into());
        };
        Ok(Information {
            Version,
            Connected: Connected == 1,
            NumLock: Indicators & 1 != 0,
            CapsLock: Indicators & 2 != 0,
            ScrollLock: Indicators & 4 != 0,
        })
    }

    // The base protocol documents three buttons. Both pointer reports
    // on firmware 1.8 expose five, verified against receiver events.
    pub fn PointerButtons(&self) -> u8 {
        match self.Version {
            0x38 => 5,
            _ => 3,
        }
    }
}

#[derive(Clone, Copy)]
pub enum Descriptor {
    Manufacturer,
    Product,
    Serial,
}

#[derive(Debug)]
pub struct Rejection(pub u8);
impl std::fmt::Display for Rejection {
    fn fmt(&self, Text: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(Text, "Serial HID rejected command ({:#04x})", self.0)
    }
}
impl std::error::Error for Rejection {}

pub struct Module<Stream: Read + Write> {
    Stream: Stream,
    Address: u8,
}

fn Checksum(Bytes: &[u8]) -> u8 {
    Bytes.iter().copied().fold(0, u8::wrapping_add)
}

impl<Stream: Read + Write> Module<Stream> {
    pub fn New(Stream: Stream, Address: u8) -> Result<Self> {
        if Address == 0xff {
            return Err(Invalid());
        }
        Ok(Self { Stream, Address })
    }
    fn Exchange(&mut self, Command: u8, Body: &[u8]) -> Result<Vec<u8>> {
        let mut Request = vec![0x57, 0xab, self.Address, Command, Body.len() as u8];
        Request.extend_from_slice(Body);
        Request.push(Checksum(&Request));
        self.Stream.write_all(&Request)?;
        self.Stream.flush()?;

        // Firmware can emit a complete status frame as the host changes
        // its keyboard LEDs. It cannot acknowledge a different command.
        for _ in 0..4 {
            let (Reply, Payload) = self.Receive()?;
            if Reply == 0x81 && Command != 1 {
                if !Information::Decode(Payload)?.Connected {
                    return Err(ErrorKind::NotConnected.into());
                }
                continue;
            }
            return match (Reply ^ Command, Payload.as_slice()) {
                (0x80, [0]) => Ok(Payload),
                (0xc0 | 0x80, [Code]) if *Code != 0 => Err(Error::other(Rejection(*Code))),
                (0x80, _) => Ok(Payload),
                _ => Err(ErrorKind::InvalidData.into()),
            };
        }
        Err(ErrorKind::InvalidData.into())
    }
    fn Receive(&mut self) -> Result<(u8, Vec<u8>)> {
        let mut Header = [0; 5];
        self.Stream.read_exact(&mut Header)?;
        let Length = usize::from(Header[4]);
        if Header[..3] != [0x57, 0xab, self.Address] || Length > 64 {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut Payload = vec![0; Length + 1];
        self.Stream.read_exact(&mut Payload)?;
        if Payload.pop() != Some(Checksum(&Header).wrapping_add(Checksum(&Payload))) {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok((Header[3], Payload))
    }
    fn Send(&mut self, Command: u8, Body: &[u8]) -> Result<()> {
        if self.Exchange(Command, Body)? != [0] {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(())
    }

    pub fn Inspect(&mut self) -> Result<Information> {
        Information::Decode(self.Exchange(1, &[])?)
    }

    fn Parameters(&mut self) -> Result<[u8; 50]> {
        let Settings: [u8; 50] = self
            .Exchange(8, &[])?
            .try_into()
            .map_err(|_| ErrorKind::InvalidData)?;
        if Settings[2] != self.Address {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(Settings)
    }

    fn VerifyTransport(&mut self, Baud: u32) -> Result<()> {
        let Settings = self.Parameters()?;
        if Settings[0] & 0x7f != 0
            || Settings[1] & 0x7f != 0
            || Settings[3..7] != Baud.to_be_bytes()
        {
            return Err(ErrorKind::Unsupported.into());
        }
        Ok(())
    }

    pub fn Verify(&mut self, Baud: u32) -> Result<Information> {
        self.VerifyTransport(Baud)?;
        let Info = self.Inspect()?;
        if !Info.Connected {
            return Err(ErrorKind::NotConnected.into());
        }
        Ok(Info)
    }

    /// The USB vendor and product ID the computer sees.
    pub fn Identity(&mut self) -> Result<(u16, u16)> {
        let Settings = self.Parameters()?;
        Ok((
            u16::from_le_bytes([Settings[11], Settings[12]]),
            u16::from_le_bytes([Settings[13], Settings[14]]),
        ))
    }

    // Persistent settings are deliberately separate from discovery and input.
    // Leave reserved fields untouched. Changes require reset and re-verification.
    pub fn Configure(
        &mut self,
        Baud: u32,
        Identity: Option<(u16, u16)>,
        Enable: &[Descriptor],
    ) -> Result<()> {
        if !matches!(Baud, DefaultBaud | FastBaud) {
            return Err(Invalid());
        }
        let mut Settings = self.Parameters()?;
        Settings[..2].fill(0);
        Settings[3..7].copy_from_slice(&Baud.to_be_bytes());
        if let Some((Vendor, Product)) = Identity {
            Settings[11..13].copy_from_slice(&Vendor.to_le_bytes());
            Settings[13..15].copy_from_slice(&Product.to_le_bytes());
        }
        for Kind in Enable {
            Settings[36] |= 0x80 | (4 >> *Kind as u8);
        }
        self.Send(9, &Settings)
    }
    pub fn Description(&mut self, Kind: Descriptor) -> Result<Vec<u8>> {
        let Data = self.Exchange(10, &[Kind as u8])?;
        match Data.as_slice() {
            [Tag, Size @ 0..=23, Text @ ..]
                if *Tag == Kind as u8 && Text.len() == usize::from(*Size) =>
            {
                Ok(Text.to_vec())
            }
            _ => Err(ErrorKind::InvalidData.into()),
        }
    }
    pub fn SetDescription(&mut self, Kind: Descriptor, Text: &str) -> Result<()> {
        if Text.len() > 23 || !Text.bytes().all(|Byte| (32..=126).contains(&Byte)) {
            return Err(Invalid());
        }
        let mut Body = vec![Kind as u8, Text.len() as u8];
        Body.extend_from_slice(Text.as_bytes());
        self.Send(11, &Body)
    }
    pub fn Reset(&mut self) -> Result<()> {
        self.Send(15, &[])
    }
}
