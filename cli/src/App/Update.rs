//! Announce and schedule updates offered by the Host.
use crate::{App::State::Settings, Locale, Messages::Message as M, Transport::Failure};
pub(super) use ArmillaryClientCore::Platform::Update::{Check, FetchOffered, Program, Remember};
use ArmillaryClientCore::Platform::Update::{Found, Installed, Standing};
use std::time::Duration;
/// Between two automatic checks of a client that stays open.
const CheckPeriod: Duration = Duration::from_secs(6 * 60 * 60);
pub(super) fn Text(Found: &Found, Locale: &Locale) -> String {
    let Release = &Found.Release;
    Locale.T(match Found.Standing {
        Standing::Current => M::UpdateCurrent { Release },
        Standing::Available => M::UpdateAvailable { Release },
        Standing::Installed => M::UpdateInstalled { Release },
    })
}
/// The automatic updates of a client that stays open.
pub(crate) struct Watch {
    Found: tokio::sync::mpsc::UnboundedReceiver<std::result::Result<String, Failure>>,
    Task: tokio::task::JoinHandle<()>,
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.Task.abort();
    }
}
impl Watch {
    /// Updates from `server` when it is the Host signed in to, unless the operator turned this off.
    pub(super) fn Start(Server: &str, Settings: &Settings) -> Option<Self> {
        if Settings.AutomaticUpdate == Some(false)
            || Settings.Server.as_deref() != Some(Server)
            || Installed().is_err()
        {
            return None;
        }
        let Server = Server.to_owned();
        let (Sender, Found) = tokio::sync::mpsc::unbounded_channel();
        let Task = tokio::spawn(async move {
            let mut Period = tokio::time::interval(CheckPeriod);
            loop {
                Period.tick().await;
                let Told = match Check(&Server, true).await {
                    Ok(Found {
                        Release,
                        Standing: Standing::Installed,
                    }) => Sender.send(Ok(Release)),
                    Ok(_) => Ok(()),
                    // A Host that distributes no client, one out of reach and an update that
                    // another client is making are not faults of this one.
                    Err(Error)
                        if Error.Disconnected()
                            || ["Client.UpdateAbsent", "Client.UpdateRunning"]
                                .contains(&Error.Code.as_str()) =>
                    {
                        Ok(())
                    }
                    Err(Error) => {
                        super::Client::Record("client update", &Error).ok();
                        Sender.send(Err(Error))
                    }
                };
                if Told.is_err() {
                    return;
                }
            }
        });
        Some(Self { Found, Task })
    }
    /// The release installed since the last call, or the fault that kept it from being installed.
    pub(crate) fn News(&mut self) -> Option<std::result::Result<String, Failure>> {
        self.Found.try_recv().ok()
    }
}
