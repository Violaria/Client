//! Only the device owner can turn these typed reports into USB transfers.
use serde::{Deserialize, Serialize};
use std::io::{Error, ErrorKind, Result};

pub mod Accessory;
pub mod Ch9329;
mod Descriptors;
pub mod Keys;
pub mod Service;
pub mod Software;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Device {
    Keyboard,
    Pointer,
    Touch,
    Consumer,
}
impl Device {
    pub const All: [Self; 4] = [Self::Keyboard, Self::Pointer, Self::Touch, Self::Consumer];
    fn Index(self) -> usize {
        self as usize
    }
    fn Empty(self) -> Report {
        match self {
            Self::Keyboard => Report::Keyboard {
                Modifiers: 0,
                Keys: [0; 6],
            },
            Self::Pointer => Report::Pointer {
                Buttons: 0,
                X: 0,
                Y: 0,
                Wheel: 0,
            },
            Self::Touch => Report::Touch {
                Fingers: [None, None],
            },
            Self::Consumer => Report::Consumer { Usage: 0 },
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Contact {
    pub X: u16,
    pub Y: u16,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub enum Report {
    Keyboard {
        Modifiers: u8,
        Keys: [u8; 6],
    },
    Pointer {
        Buttons: u8,
        X: i16,
        Y: i16,
        Wheel: i8,
    },
    AbsolutePointer {
        Buttons: u8,
        Position: Contact,
        Wheel: i8,
    },
    Touch {
        Fingers: [Option<Contact>; 2],
    },
    Consumer {
        Usage: u16,
    },
    /// One character, whatever the keyboard layout and the input method are.
    Character(char),
}

fn Invalid() -> Error {
    Error::new(ErrorKind::InvalidInput, "Malformed HID report")
}

impl Report {
    fn Encode(self) -> Result<(Device, Vec<u8>, bool)> {
        match self {
            Self::Keyboard { Modifiers, Keys } => {
                let mut Data = vec![Modifiers, 0];
                for (Index, Key) in Keys.iter().enumerate() {
                    if *Key != 0 && (!(4..=231).contains(Key) || Keys[..Index].contains(Key)) {
                        return Err(Invalid());
                    }
                    Data.push(*Key);
                }
                Ok((Device::Keyboard, Data, Modifiers != 0 || Keys != [0; 6]))
            }
            Self::Pointer {
                Buttons,
                X,
                Y,
                Wheel,
            } => {
                if Buttons > 31 || X == i16::MIN || Y == i16::MIN || Wheel == i8::MIN {
                    return Err(Invalid());
                }
                let mut Data = vec![Buttons];
                Data.extend(X.to_le_bytes());
                Data.extend(Y.to_le_bytes());
                Data.push(Wheel as u8);
                Ok((Device::Pointer, Data, Buttons != 0))
            }
            Self::AbsolutePointer { .. } | Self::Character(_) => Err(ErrorKind::Unsupported.into()),
            Self::Touch { Fingers } => {
                let mut Data = Vec::with_capacity(13);
                for (Index, Finger) in Fingers.iter().enumerate() {
                    let Contact { X, Y } = match Finger {
                        Some(Contact) => *Contact,
                        None => Contact { X: 0, Y: 0 },
                    };
                    if X > 32767 || Y > 32767 {
                        return Err(Invalid());
                    }
                    Data.extend([u8::from(Finger.is_some()), Index as u8]);
                    Data.extend(X.to_le_bytes());
                    Data.extend(Y.to_le_bytes());
                }
                let Count = Fingers.iter().flatten().count() as u8;
                Data.push(Count);
                Ok((Device::Touch, Data, Count != 0))
            }
            Self::Consumer { Usage } => {
                if !matches!(
                    Usage,
                    0 | 0x224 | 0x223 | 0xe9 | 0xea | 0xe2 | 0xcd | 0xb5 | 0xb6
                ) {
                    return Err(Invalid());
                }
                Ok((Device::Consumer, Usage.to_le_bytes().to_vec(), Usage != 0))
            }
        }
    }
}

/// Last observed transport state. Delivery never proves an application effect.
/// This intentionally carries no receiver identifiers or key material.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    Ready,
    Uncertain,
    Closed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Receiver {
    Registered,
    Unknown,
    Detached,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status {
    pub Connection: Connection,
    pub Receiver: Receiver,
}

#[derive(Clone, Copy, Default)]
struct Presses([Option<Report>; 4]);
impl Presses {
    fn Record(&mut self, Part: Device, Report: Report, Down: bool) {
        self.0[Part.Index()] = Down.then_some(Report);
    }
}

/// Transport success establishes delivery only. UI verification stays with the node.
pub trait Output {
    fn Heartbeat(&mut self) -> Result<()> {
        Ok(())
    }
    fn Send(&mut self, Report: Report) -> Result<()>;
    fn Release(&mut self) -> Result<()> {
        // Keep trying the remaining interfaces after the first failure.
        let mut Result = Ok(());
        for Part in Device::All {
            Result = Result.and(self.ReleaseDevice(Part));
        }
        Result
    }
    fn Status(&self) -> Status;
    fn Pressed(&self, Device: Device) -> Option<Report>;
    fn Held(&self, Device: Device) -> bool {
        self.Pressed(Device).is_some()
    }
    fn ReleaseDevice(&mut self, Part: Device) -> Result<()>;
    fn Close(&mut self) -> Result<()>;
}

use std::time::Duration;
pub const Maximum: u64 = 1024;
pub const Reset: Duration = Duration::from_secs(2);
pub const Timeouts: [&str; 4] = ["1000", "1500", "2000", "3000"];
pub fn Watchdog(Value: &str) -> Result<Duration> {
    if !Timeouts.contains(&Value) {
        return Err(Invalid());
    }
    Ok(Duration::from_millis(Value.parse().map_err(|_| Invalid())?))
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub Bus: u8,
    pub Address: u8,
    pub Serial: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub enum Request {
    Heartbeat,
    Send(Report),
    Release,
    Close,
}

#[cfg(test)]
mod Tests;
