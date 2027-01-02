//! Platform-neutral component registry. Drivers own discovery and their
//! settings. The Host only selects from the node's current offers.
use ArmillaryKernel::Screen::{ValidateCatalog, ValidateConfiguration};
use ArmillaryProtocol::{
    ScreenCatalog, ScreenComponent, ScreenConfiguration, ScreenOffering, ScreenRole,
};
use futures_util::future::BoxFuture;

#[cfg(target_os = "linux")]
pub(crate) mod Emergency;
pub(crate) mod Helper;
pub mod Motion;
pub(crate) mod Node;
mod Operation;
mod Placement;
pub mod Playback;
mod Session;
mod Timing;
mod Walk;
pub use Session::{Blocked, Session as Loop};
pub use Timing::Timing as MotionPolicy;

pub use ArmillaryKernel::Screen::{
    Capabilities, DesktopPart, Equipment, Method, Missing, Positioning,
};
pub trait Discovery<Context>: Send + Sync {
    fn Id(&self) -> &'static str;
    fn Discover<'a>(&'a self, Context: &'a Context) -> BoxFuture<'a, Vec<Offer>>;
}
pub struct Offer {
    pub Endpoint: String,
    pub Title: String,
    pub Capabilities: Capabilities,
    pub Parameters: Vec<ArmillaryProtocol::ScreenParameter>,
}
/// Adds the place to titles that would otherwise read the same.
pub(crate) fn Distinguish(Offers: Vec<(Offer, Option<String>)>) -> Vec<Offer> {
    let mut Count: std::collections::BTreeMap<String, usize> = Default::default();
    for (Offer, _) in &Offers {
        *Count.entry(Offer.Title.clone()).or_default() += 1;
    }
    let Told = |(mut Offer, Place): (Offer, Option<String>)| {
        if let Some(Place) = Place.filter(|_| Count[&Offer.Title] > 1) {
            Offer.Title = format!("{} ({Place})", Offer.Title);
        }
        Offer
    };
    Offers.into_iter().map(Told).collect()
}

#[derive(Clone)]
pub struct VideoFrame<Image> {
    pub Number: u64,
    pub Width: u32,
    pub Height: u32,
    pub Rotation: u16,
    pub Picture: Image,
    pub Audio: Option<Vec<u8>>,
}

pub trait PictureSource<Context, Query>: Discovery<Context> {
    type Image;
    fn Sample<'a>(
        &'a self,
        Selection: Option<&'a ScreenComponent>,
        Query: Query,
    ) -> BoxFuture<'a, Result<VideoFrame<Self::Image>, Missing>>;
    /// Programs that write what the source plays to their output, as 48 kHz
    /// stereo in 16 bits. The first one installed is used.
    fn Sound<'a>(
        &'a self,
        _Selection: &'a ScreenComponent,
    ) -> BoxFuture<'a, Result<Vec<tokio::process::Command>, Missing>> {
        Box::pin(async { Err(Missing::Sound) })
    }
}
/// A worker may outlive a cancelled request. Keep the exact lease locked
/// until its owner has positively confirmed release, including on takeover.
pub struct Ownership {
    Stop: tokio::sync::watch::Receiver<()>,
    _Lock: std::fs::File,
    Hold: std::path::PathBuf,
}
impl Ownership {
    pub(crate) fn Retain(
        Permit: &crate::Interaction::Permit,
        Base: &std::path::Path,
    ) -> Result<Self, Missing> {
        Ok(Self {
            Stop: Permit.Subscribe(Base),
            _Lock: Permit.Retain().map_err(|_| Missing::Input)?,
            Hold: Base.with_extension("hold"),
        })
    }
    pub fn Cancelled(&self) -> bool {
        self.Stop.has_changed().is_err() || crate::Interaction::Interrupted(&self.Hold)
    }
    pub async fn Stopped(&self) {
        let mut Watch = self.Stop.clone();
        if Watch.changed().await.is_ok() {
            unreachable!("stop channel sends no values")
        }
    }
    pub fn Unconfirmed(self) {
        use std::io::Write;
        let Result = (|| -> std::io::Result<()> {
            let mut File = crate::Platform::PrivateFile()
                .create_new(true)
                .write(true)
                .open(&self.Hold)?;
            File.write_all(b"Pause")?;
            File.sync_all()?;
            crate::Durable::SyncDirectory(
                self.Hold.parent().ok_or(std::io::ErrorKind::InvalidInput)?,
            )
        })();
        if let Err(E) = Result
            && E.kind() != std::io::ErrorKind::AlreadyExists
        {
            // If even the hold marker cannot be persisted, do not let
            // another process acquire the receiver through this lease.
            std::mem::forget(self._Lock);
            if std::io::stderr()
                .write_all(b"Screen release requires local review\n")
                .is_err()
            {
                // The exclusive lease still fences all subsequent input.
            }
        }
    }
}
pub trait InputBackend<Context>: Discovery<Context> {
    type Session;
    /// Used only in the shared contract suite. The fixture may substitute
    /// external transports, but must return the production driver session.
    #[cfg(test)]
    fn Fixture(&self) -> (Capabilities, Self::Session);
    fn Open<'a>(
        &'a self,
        Context: &'a Context,
        Selection: &'a ScreenComponent,
        Ownership: Ownership,
    ) -> BoxFuture<'a, Result<Self::Session, Missing>>;
}
pub trait TargetExtras<Context, Query>: Discovery<Context> {
    type Answer;
    type Error;
    fn Read<'a>(
        &'a self,
        Selection: Option<&'a ScreenComponent>,
        Query: Query,
    ) -> BoxFuture<'a, Result<Self::Answer, Self::Error>>;
}

/// Each component table is typed. Driver IDs are data, never dispatch opcodes.
pub struct Registry<S, I, E> {
    pub Sources: Vec<S>,
    pub Inputs: Vec<I>,
    pub Extras: Vec<E>,
}
pub struct Inventory {
    pub Catalog: ScreenCatalog,
}
impl Inventory {
    pub fn Equipment(&self, Choice: &ScreenConfiguration) -> Result<Equipment, Missing> {
        ValidateConfiguration(&self.Catalog, Choice).map_err(|_| Missing::InvalidConfiguration)?;
        Equipment::Select(&self.Catalog, Choice)
    }
}
pub struct Assembly<'a, S, I, E> {
    pub Source: &'a S,
    pub Input: &'a I,
    pub Extras: Vec<&'a E>,
}
impl<S, I, E> Registry<S, I, E> {
    pub async fn Scan<C: Sync>(&self, Context: &C) -> Result<Inventory, Missing>
    where
        S: Discovery<C>,
        I: Discovery<C>,
        E: Discovery<C>,
    {
        async fn Collect<C: Sync, D: Discovery<C>>(
            Context: &C,
            Role: ScreenRole,
            Drivers: &[D],
            List: &mut Vec<ScreenOffering>,
        ) -> Result<(), Missing> {
            let mut Seen = std::collections::BTreeSet::new();
            for Driver in Drivers {
                if !Seen.insert(Driver.Id()) {
                    return Err(Missing::InvalidConfiguration);
                }
                for Offer in Driver.Discover(Context).await {
                    List.push(ScreenOffering {
                        Driver: Driver.Id().into(),
                        Endpoint: Offer.Endpoint,
                        Role: Role.clone(),
                        Title: Offer.Title,
                        Capabilities: Offer.Capabilities.Describe(),
                        Parameters: Offer.Parameters,
                    });
                }
            }
            Ok(())
        }
        let mut Items = Vec::new();

        Collect(Context, ScreenRole::Source, &self.Sources, &mut Items).await?;
        Collect(Context, ScreenRole::Input, &self.Inputs, &mut Items).await?;
        Collect(Context, ScreenRole::Extra, &self.Extras, &mut Items).await?;
        let Catalog = ScreenCatalog { Items };
        ValidateCatalog(&Catalog).map_err(|_| Missing::InvalidConfiguration)?;
        Ok(Inventory { Catalog })
    }
    pub fn Compose<C>(
        &self,
        Catalog: &ScreenCatalog,
        Choice: &ScreenConfiguration,
    ) -> Result<Assembly<'_, S, I, E>, Missing>
    where
        S: Discovery<C>,
        I: Discovery<C>,
        E: Discovery<C>,
    {
        ValidateConfiguration(Catalog, Choice).map_err(|_| Missing::InvalidConfiguration)?;
        Ok(Assembly {
            Source: self
                .Sources
                .iter()
                .find(|D| D.Id() == Choice.Source.Driver)
                .ok_or(Missing::Source)?,
            Input: self
                .Inputs
                .iter()
                .find(|D| D.Id() == Choice.Input.Driver)
                .ok_or(Missing::Input)?,
            Extras: Choice
                .Extras
                .iter()
                .map(|X| {
                    self.Extras
                        .iter()
                        .find(|D| D.Id() == X.Driver)
                        .ok_or(Missing::Extra)
                })
                .collect::<Result<_, _>>()?,
        })
    }
}
impl<C, T: Discovery<C> + ?Sized> Discovery<C> for &T {
    fn Id(&self) -> &'static str {
        (**self).Id()
    }
    fn Discover<'a>(&'a self, Context: &'a C) -> BoxFuture<'a, Vec<Offer>> {
        (**self).Discover(Context)
    }
}

#[cfg(test)]
mod Tests;

use ArmillaryProtocol::ScreenParameter;
pub struct LoopOptions<'a> {
    pub Modes: &'a [&'a str],
    pub Steps: &'a [&'a str],
    pub Seconds: &'a [&'a str],
}
impl Default for LoopOptions<'static> {
    fn default() -> Self {
        Self {
            Modes: &["Drive", "Guide", "DryRun", "Background"],
            Steps: &["1", "3", "5", "10", "20", "50", "100", "256"],
            Seconds: &["15", "30", "60", "120", "300", "600"],
        }
    }
}
impl Offer {
    pub fn WithMotion(mut self) -> Self {
        self.Parameters
            .extend(Timing::Parameters(&self.Capabilities));
        self
    }
    pub fn WithLoop(mut self, Options: LoopOptions<'_>) -> Self {
        self.Parameters.extend(
            ArmillaryKernel::Screen::LoopPolicy::Defaults
                .into_iter()
                .zip([Options.Modes, Options.Steps, Options.Seconds])
                .map(|((Name, Default), Choices)| ScreenParameter {
                    Name: Name.into(),
                    Default: Default.into(),
                    Choices: Choices.iter().map(|C| (*C).into()).collect(),
                }),
        );
        self
    }
}
