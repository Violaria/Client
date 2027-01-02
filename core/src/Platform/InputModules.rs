//! Reading and changing what a serial keyboard and mouse module keeps. The
//! module must be free: one that a computer's input uses right now is refused.
use crate::Transport::{Failure, Result};
use serde::Serialize;

/// What a module keeps across restarts.
#[derive(Clone, Debug, Serialize)]
pub struct Settings {
    pub Baud: u32,
    /// Vendor and product ID in hexadecimal.
    pub UsbId: String,
    pub Manufacturer: String,
    pub Product: String,
    pub Serial: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct Module {
    pub Port: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub Settings: Option<Settings>,
    /// Why the module could not be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub Error: Option<String>,
}
#[derive(Clone, Debug, Default)]
pub struct Change {
    pub Baud: Option<u32>,
    pub UsbId: Option<String>,
    pub Manufacturer: Option<String>,
    pub Product: Option<String>,
    pub Serial: Option<String>,
}
fn Refused(Reason: impl std::fmt::Display) -> Failure {
    Failure::New("Device.InputModule", Reason.to_string())
}
/// `1a86:e129` as its two numbers.
fn Identity(Text: &str) -> Result<(u16, u16)> {
    let Number = |Part: &str| {
        (Part.len() == 4)
            .then(|| u16::from_str_radix(Part, 16).ok())
            .flatten()
    };
    Text.split_once(':')
        .and_then(|(Vendor, Product)| Some((Number(Vendor)?, Number(Product)?)))
        .ok_or_else(|| {
            Failure::New(
                "Request.Invalid",
                "A USB ID is written as two hexadecimal numbers, such as 1a86:e129",
            )
        })
}

#[cfg(target_os = "linux")]
mod Linux {
    use super::{Change, Identity, Module, Refused, Result, Settings};
    use ArmillaryHid::Ch9329::{DefaultBaud, Descriptor, Port};
    use std::{io, time::Duration};

    /// The module starts again in this time and has then joined the computer's USB.
    const Restart: Duration = Duration::from_secs(2);

    fn Read(Port: Port::Endpoint) -> io::Result<Settings> {
        let (Port, _) = Port.Detect()?;
        let mut Module = Port.Open()?;
        let (Vendor, Product) = Module.Identity()?;
        let mut Text = |Kind| {
            // A text that was never set reads as bytes without a meaning.
            Module.Description(Kind).map(|Bytes| {
                let Set = Bytes.iter().all(|Byte| (32..=126).contains(Byte));
                Bytes
                    .into_iter()
                    .filter(|_| Set)
                    .map(char::from)
                    .collect::<String>()
            })
        };
        Ok(Settings {
            Baud: Port.Baud,
            UsbId: format!("{Vendor:04x}:{Product:04x}"),
            Manufacturer: Text(Descriptor::Manufacturer)?,
            Product: Text(Descriptor::Product)?,
            Serial: Text(Descriptor::Serial)?,
        })
    }
    fn Shown(Port: Port::Endpoint) -> Module {
        let Name = Port.Port.clone();
        let (Settings, Error) = match Read(Port) {
            Ok(Settings) => (Some(Settings), None),
            Err(Error) => (None, Some(Error.to_string())),
        };
        Module {
            Port: Name,
            Settings,
            Error,
        }
    }
    fn Found() -> Result<Vec<Port::Bridge>> {
        let Bridges = super::super::Serial::Bridges().map_err(Refused)?;
        Ok(Bridges.into_iter().map(|(Bridge, _)| Bridge).collect())
    }
    fn Named(Name: &str) -> Result<Port::Endpoint> {
        Found()?
            .into_iter()
            .map(|Bridge| Bridge.Port)
            .find(|Port| Port.Port == Name)
            .ok_or_else(|| Refused(format!("No module is connected at {Name}")))
    }
    pub(super) fn List() -> Result<Vec<Module>> {
        Ok(Found()?
            .into_iter()
            .filter(|Bridge| Bridge.Known)
            .map(|Bridge| Shown(Bridge.Port))
            .collect())
    }
    pub(super) fn Configure(Name: &str, Change: &Change) -> Result<Module> {
        let Identity = Change.UsbId.as_deref().map(Identity).transpose()?;
        let Texts: Vec<_> = [
            (Descriptor::Manufacturer, &Change.Manufacturer),
            (Descriptor::Product, &Change.Product),
            (Descriptor::Serial, &Change.Serial),
        ]
        .into_iter()
        .filter_map(|(Kind, Text)| Text.as_ref().map(|Text| (Kind, Text)))
        .collect();
        for (_, Text) in &Texts {
            if Text.len() > 23 || !Text.bytes().all(|Byte| (32..=126).contains(&Byte)) {
                return Err(Refused("A USB description holds up to 23 ASCII characters"));
            }
        }
        let (Port, _) = Named(Name)?.Detect().map_err(Refused)?;
        let Baud = Change.Baud.map_or(Port.Baud, |Baud| Baud);
        let Kinds: Vec<_> = Texts.iter().map(|(Kind, _)| *Kind).collect();
        let Apply = || -> io::Result<()> {
            let mut Module = Port.Open()?;
            Module.ReleaseAll()?;
            for (Kind, Text) in &Texts {
                Module.SetDescription(*Kind, Text)?;
            }
            // The rate changes last, when the module restarts.
            Module.Configure(Baud, Identity, &Kinds)?;
            Module.Reset()
        };
        Apply().map_err(Refused)?;
        std::thread::sleep(Restart);
        let Settled = Shown(Named(Name)?);
        match &Settled.Settings {
            Some(Settings) if Settings.Baud == Baud => Ok(Settled),
            Some(_) => Err(Refused(format!(
                "The module kept its serial rate instead of {Baud}"
            ))),
            None => Err(Refused(format!(
                "The module does not answer after the restart. Its factory rate is {DefaultBaud}."
            ))),
        }
    }
}

#[cfg(target_os = "linux")]
async fn Blocking<T: Send + 'static>(
    Work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(Work).await.map_err(Refused)?
}
/// Every connected module with what it keeps.
#[cfg(target_os = "linux")]
pub async fn List() -> Result<Vec<Module>> {
    Blocking(Linux::List).await
}
/// Changes what the module at `Port` keeps and reads it back.
#[cfg(target_os = "linux")]
pub async fn Configure(Port: &str, Change: Change) -> Result<Module> {
    let Port = Port.to_owned();
    Blocking(move || Linux::Configure(&Port, &Change)).await
}
#[cfg(not(target_os = "linux"))]
pub async fn List() -> Result<Vec<Module>> {
    Ok(Vec::new())
}
#[cfg(not(target_os = "linux"))]
pub async fn Configure(_: &str, Change: Change) -> Result<Module> {
    if let Some(Text) = &Change.UsbId {
        Identity(Text)?;
    }
    Err(Refused(
        "Serial keyboard and mouse modules are set up on a Linux device",
    ))
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn AUsbIdIsTwoFourDigitNumbers() {
        assert_eq!(Identity("1a86:e129").unwrap(), (0x1a86, 0xe129));
        for Text in ["1a86", "1a86:", "1a86:e12", "1a86:e129a", "xyzw:0000"] {
            assert!(Identity(Text).is_err(), "{Text}");
        }
    }
}
