//! The keyboard and mouse of this computer without hardware: its own system
//! delivers the input, and a process of its own holds it for one step.
#[cfg(target_os = "linux")]
use super::Portal;
use crate::Platform::Helpers;
use crate::Screens::{
    Capabilities, Discovery,
    Helper::{Held, Pipe},
    Missing, Node, Offer,
};
use ArmillaryHid::Reset;
#[cfg(target_os = "linux")]
use ArmillaryHid::Software::Linux as Software;
#[cfg(target_os = "macos")]
use ArmillaryHid::Software::Mac as Software;
#[cfg(windows)]
use ArmillaryHid::Software::Windows as Software;
use ArmillaryProtocol::{ScreenAvailability, ScreenComponent, ScreenInputState};
use futures_util::future::BoxFuture;
use std::time::Duration;

pub(crate) struct System;
const Reply: Duration = Duration::from_millis(600);
/// The largest coordinate, with the whole desktop between zero and it.
const Range: u32 = 65_535;

/// macOS takes these keys from its own devices only.
const MediaKeys: &[&str] = if cfg!(target_os = "macos") {
    &[]
} else {
    &[
        "VolumeUp",
        "VolumeDown",
        "Mute",
        "PlayPause",
        "NextTrack",
        "PreviousTrack",
    ]
};
fn Declaration(AnyLetter: bool) -> Capabilities {
    Capabilities {
        AbsoluteRange: Range,
        SystemDesktop: true,
        Buttons: 5,
        DoubleClick: true,
        Wheel: true,
        KeyboardKeys: 6,
        AsciiText: true,
        UnicodeText: AnyLetter,
        ConsumerKeys: MediaKeys.iter().copied().map(String::from).collect(),
        ResetTimeoutMs: Reset.as_millis() as u32,
        ..Default::default()
    }
}
impl Discovery<()> for System {
    fn Id(&self) -> &'static str {
        "SystemInput"
    }
    fn Discover<'a>(&'a self, _: &'a ()) -> BoxFuture<'a, Vec<Offer>> {
        Box::pin(async {
            let Ok(Some((Title, AnyLetter))) = tokio::task::spawn_blocking(Title).await else {
                return vec![];
            };
            let Offer = Offer {
                Endpoint: "system".into(),
                Title: Title.into(),
                Capabilities: Declaration(AnyLetter),
                Parameters: vec![],
            };
            vec![Offer.WithMotion().WithLoop(Default::default())]
        })
    }
}
/// What the system calls itself, when it takes input, and whether it takes
/// every character.
fn Title() -> Option<(&'static str, bool)> {
    #[cfg(target_os = "linux")]
    return Software::Place::Find()?
        .Title()
        .map(|Title| (Title, true))
        .or_else(|| Portal::Ask().then(|| ("Wayland", Portal::AnyLetter())));
    #[cfg(target_os = "macos")]
    {
        Software::Ask();
        Some(("macOS", true))
    }
    #[cfg(windows)]
    Some(("Windows", true))
}
async fn Shown() -> bool {
    // It may ask other programs of the system.
    #[cfg(target_os = "linux")]
    let Ready = || Software::Shown() && Portal::Way().is_ok();
    #[cfg(not(target_os = "linux"))]
    let Ready = Software::Shown;
    let Answer = tokio::task::spawn_blocking(Ready).await;
    Answer.is_ok_and(|Ready| Ready)
}
async fn Open() -> Result<Pipe, Missing> {
    let Program = Helpers::InputOwner(Reset).ok_or(Missing::Input)?;
    #[cfg(target_os = "linux")]
    let Program = Through(Program).await?;
    Pipe::Open(Program, &(), Some(Reset), Reply).await
}
/// Shows the process the way to the desktop.
#[cfg(target_os = "linux")]
pub(crate) async fn Through(
    mut Program: tokio::process::Command,
) -> Result<tokio::process::Command, Missing> {
    let Found = tokio::task::spawn_blocking(Portal::Way).await;
    let Found = Found.map_err(|_| Missing::Input)?;
    if let Portal::Way::Door(Door) = Found.map_err(|_| Missing::Protected)? {
        Program.env(ArmillaryHid::Software::Portal::DoorName, Door);
    }
    Ok(Program)
}
impl Node::Channel for System {
    fn State<'a>(
        &'a self,
        _: &'a ScreenComponent,
    ) -> BoxFuture<'a, Result<ScreenInputState, Missing>> {
        Box::pin(async {
            Ok(ScreenInputState {
                State: if Shown().await {
                    ScreenAvailability::Ready
                } else {
                    ScreenAvailability::Blocked
                },
                Indicators: vec![],
                Paused: None,
            })
        })
    }
    fn Pointer<'a>(
        &'a self,
        _: &'a ScreenComponent,
    ) -> BoxFuture<'a, Result<Box<dyn Node::Pointer>, Missing>> {
        Box::pin(async { Ok(Box::new(Held(Open().await?, Range)) as Box<dyn Node::Pointer>) })
    }
    fn Connect<'a>(&'a self, _: &'a ScreenComponent) -> BoxFuture<'a, Result<Pipe, Missing>> {
        Box::pin(async {
            if !Shown().await {
                return Err(Missing::Protected);
            }
            Open().await
        })
    }
}

/// The hand of a test machine. ARMILLARY_CLIENT names the client program.
#[cfg(all(test, target_os = "linux"))]
pub(crate) async fn LiveHand() -> Result<Pipe, Missing> {
    use ArmillaryHid::Software::Owner;
    let Client = std::env::var_os("ARMILLARY_CLIENT").ok_or(Missing::Input)?;
    let mut Program = tokio::process::Command::new(Client);
    Program.arg(Owner).arg(Reset.as_millis().to_string());
    Pipe::Open(Through(Program).await?, &(), Some(Reset), Reply).await
}
#[cfg(all(test, target_os = "linux"))]
mod Tests {
    use super::*;
    use crate::Platform::Video::Screens;
    use crate::Screens::{
        Node::{Channel, Detail},
        PictureSource,
    };
    use ArmillaryHid::{Report, Request};
    use std::{collections::BTreeMap, time::Instant};

    /// Needs a person who signs in again within half a minute after the
    /// program that ARMILLARY_LOCK names locked the desktop.
    #[tokio::test]
    #[ignore = "locks the desktop of a test machine"]
    async fn LiveLock() {
        let Component = |Driver: &str, Endpoint: &str| ScreenComponent {
            Driver: Driver.into(),
            Endpoint: Endpoint.into(),
            Settings: BTreeMap::new(),
        };
        let Hand = Component("SystemInput", "system");
        let Until = async |Wanted: ScreenAvailability, Limit: u64| {
            let Start = Instant::now();
            while System.State(&Hand).await.unwrap().State != Wanted {
                assert!(Start.elapsed() < Duration::from_secs(Limit), "{Wanted:?}");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Start.elapsed()
        };
        let Offers = Screens.Discover(&()).await;
        let Offered = Component(Screens.Id(), &Offers[0].Endpoint);
        let See = || Screens.Sample(Some(&Offered), Detail::Readable);
        let Letter = Request::Send(Report::Character('x'));
        let Brief = Duration::from_secs(1);
        let Opened = Until(ScreenAvailability::Ready, 25).await;
        let mut Early = LiveHand().await.unwrap();
        See().await.unwrap();
        let Lock = std::env::var_os("ARMILLARY_LOCK").unwrap();
        assert!(std::process::Command::new(Lock).status().unwrap().success());
        let Locked = Until(ScreenAvailability::Blocked, 8).await;
        // A hand from before is no way around it.
        let Kept = Early.Exchange(&Letter, Brief).await;
        assert!(matches!(Kept, Err(Missing::Protected)), "{:?}", Kept.err());
        let Again = System.Connect(&Hand).await;
        assert!(matches!(Again, Err(Missing::Protected)));
        // The picture ends with the next look at the lock.
        let Start = Instant::now();
        while !matches!(See().await, Err(Missing::Protected)) {
            assert!(Start.elapsed() < Duration::from_secs(4));
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let Dark = Start.elapsed();
        std::fs::write(std::env::temp_dir().join("locked"), "").unwrap();
        Until(ScreenAvailability::Ready, 30).await;
        let Start = Instant::now();
        See().await.unwrap();
        let mut Later = LiveHand().await.unwrap();
        Later.Exchange(&Letter, Brief).await.unwrap();
        Later.Exchange(&Request::Release, Brief).await.unwrap();
        let Told = format!(
            "ready {Opened:?} locked {Locked:?} dark {Dark:?} back {:?}\n",
            Start.elapsed()
        );
        std::fs::write(std::env::temp_dir().join("lock.txt"), Told).unwrap();
    }
}
