//! A serial keyboard and mouse module. Discovery names candidates from the
//! system's list alone; the module is asked only once it has been selected.
use crate::Screens::{
    Capabilities, Discovery, Distinguish,
    Helper::{Held, Pipe, Receiver},
    Missing, Node, Offer,
};
use ArmillaryHid::Ch9329;
use ArmillaryProtocol::{
    ScreenAvailability, ScreenComponent, ScreenIndicator, ScreenInputState, ScreenParameter,
};
use futures_util::future::BoxFuture;
use sha2::{Digest, Sha256};
use std::time::Duration;

pub(crate) struct Module;
// Every report is acknowledged over the serial line.
const Reply: Duration = Duration::from_millis(600);

fn Declaration() -> Capabilities {
    Capabilities {
        AbsoluteRange: Ch9329::MaximumPosition.into(),
        RelativeRange: 127,
        CalibrationPending: true,
        Buttons: 5,
        DoubleClick: true,
        Wheel: true,
        KeyboardKeys: 6,
        AsciiText: true,
        Layouts: vec!["US".into()],
        ConsumerKeys: [
            "VolumeUp",
            "VolumeDown",
            "Mute",
            "PlayPause",
            "NextTrack",
            "PreviousTrack",
        ]
        .map(String::from)
        .into(),
        LedReadback: true,
        ResetTimeoutMs: ArmillaryHid::Reset.as_millis() as u32,
        ..Default::default()
    }
}
fn Name(Port: &str) -> String {
    Sha256::digest(Port)
        .iter()
        .map(|Byte| format!("{Byte:02x}"))
        .collect()
}
async fn Blocking<T: Send + 'static>(
    Work: impl FnOnce() -> Result<T, Missing> + Send + 'static,
) -> Result<T, Missing> {
    tokio::task::spawn_blocking(Work)
        .await
        .map_err(|_| Missing::Input)?
}
/// Every USB serial port with where it is plugged in.
pub(super) fn Bridges() -> std::io::Result<Vec<(Ch9329::Port::Bridge, Option<String>)>> {
    Ok(super::UsbLinks::Links("serial", "tty")?
        .into_iter()
        .filter_map(|Link| Some((Ch9329::Port::Bridge::At(&Link.Path)?, Link.Place)))
        .collect())
}
/// Every port with its title. One with another bridge comes last and carries
/// that bridge's name, so that a person can tell it apart and pick it.
fn Ports() -> Result<Vec<Found>, Missing> {
    let mut Bridges = Bridges().map_err(|_| Missing::Input)?;
    Bridges.sort_by_key(|(Bridge, _)| !Bridge.Known);
    Ok(Bridges
        .into_iter()
        .map(|(Bridge, Place)| Found {
            Title: if Bridge.Known {
                "CH9329".to_owned()
            } else {
                Other(&Bridge.Port.Port, &Bridge.Product)
            },
            Port: Bridge.Port,
            Place,
        })
        .collect())
}
struct Found {
    Port: Ch9329::Port::Endpoint,
    Title: String,
    Place: Option<String>,
}
fn Other(Port: &str, Product: &str) -> String {
    let Shown: String = if Product.is_empty() { Port } else { Product }
        .chars()
        .filter(|Letter| !Letter.is_control())
        .take(64)
        .collect();
    format!("CH9329 · {Shown}")
}
async fn Detect(
    Choice: &ScreenComponent,
) -> Result<(Ch9329::Port::Endpoint, Ch9329::Information), Missing> {
    let Wanted = Choice.Endpoint.clone();
    Blocking(move || {
        Ports()?
            .into_iter()
            .find(|Found| Name(&Found.Port.Port) == Wanted)
            .ok_or(Missing::Input)?
            .Port
            .Detect()
            .map_err(|_| Missing::Input)
    })
    .await
}
impl Discovery<()> for Module {
    fn Id(&self) -> &'static str {
        "CH9329"
    }
    fn Discover<'a>(&'a self, _: &'a ()) -> BoxFuture<'a, Vec<Offer>> {
        Box::pin(async {
            let Ok(Found) = Blocking(Ports).await else {
                return vec![];
            };
            let Offers = Found.into_iter().take(16).map(|Found| {
                let Offer = Offer {
                    Endpoint: Name(&Found.Port.Port),
                    Title: Found.Title,
                    Capabilities: Declaration(),
                    Parameters: vec![],
                };
                let mut Item = Offer.WithMotion().WithLoop(Default::default());
                Item.Parameters.push(ScreenParameter {
                    Name: "GuideColor".into(),
                    Default: "Amber".into(),
                    Choices: ["Amber", "Blue", "Crimson"].map(String::from).into(),
                });
                (Item, Found.Place.map(|Place| format!("USB {Place}")))
            });
            Distinguish(Offers.collect())
        })
    }
}
impl Node::Channel for Module {
    fn State<'a>(
        &'a self,
        Choice: &'a ScreenComponent,
    ) -> BoxFuture<'a, Result<ScreenInputState, Missing>> {
        Box::pin(async move {
            let (_, Info) = Detect(Choice).await?;
            let Lit = [
                (Info.NumLock, ScreenIndicator::NumLock),
                (Info.CapsLock, ScreenIndicator::CapsLock),
                (Info.ScrollLock, ScreenIndicator::ScrollLock),
            ];
            Ok(ScreenInputState {
                State: if Info.Connected {
                    ScreenAvailability::Ready
                } else {
                    ScreenAvailability::Disconnected
                },
                Indicators: Lit
                    .into_iter()
                    .filter_map(|(On, Lamp)| On.then_some(Lamp))
                    .collect(),
                Paused: None,
            })
        })
    }
    fn Pointer<'a>(
        &'a self,
        Choice: &'a ScreenComponent,
    ) -> BoxFuture<'a, Result<Box<dyn Node::Pointer>, Missing>> {
        Box::pin(async move {
            let Mouse = Held(Open(Choice).await?, Ch9329::MaximumPosition.into());
            Ok(Box::new(Mouse) as Box<dyn Node::Pointer>)
        })
    }
    fn Connect<'a>(&'a self, Choice: &'a ScreenComponent) -> BoxFuture<'a, Result<Pipe, Missing>> {
        Box::pin(Open(Choice))
    }
}
async fn Open(Choice: &ScreenComponent) -> Result<Pipe, Missing> {
    let (Port, Info) = Detect(Choice).await?;
    if !Info.Connected {
        return Err(Missing::Input);
    }
    let Limit = Some(ArmillaryHid::Reset);
    Pipe::Open(Receiver(Limit), &Port, Limit, Reply).await
}
#[cfg(test)]
mod Tests {
    use super::*;

    #[test]
    fn AnotherBridgeIsNamedByItsProductOrItsPort() {
        assert_eq!(Other("usb-Maker-if00", "USB UART\n"), "CH9329 · USB UART");
        assert_eq!(Other("usb-Maker-if00", ""), "CH9329 · usb-Maker-if00");
        assert!(Other("usb", &"x".repeat(200)).chars().count() <= 96);
    }
}
