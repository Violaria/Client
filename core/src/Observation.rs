//! UI-independent durable observation. Cancellation drops the current subscription.
use crate::{
    Ports::{ClientPort, Command, SessionCommand, Subscription},
    Transport::{Failure, Projection, Result, ValidateSnapshot},
};
use ArmillaryProtocol::Event;
use serde_json::Value;
use std::time::Duration;
pub enum Update {
    Event(Event),
    Snapshot(Value),
    Reconnecting,
}
/// First delay before reconnecting; each further consecutive failure doubles it.
pub const ReconnectInitial: Duration =
    Duration::from_millis(ArmillaryProtocol::LimitReconnectInitialMilliseconds);
/// Longest delay between reconnection attempts.
pub const ReconnectLimit: Duration =
    Duration::from_millis(ArmillaryProtocol::LimitReconnectLimitMilliseconds);
/// Consecutive snapshot reloads without an accepted event before observation fails.
const ResetLimit: u32 = 3;

/// Delay before the next attempt after `failures` consecutive connection failures.
pub fn ReconnectDelay(Failures: u32) -> Duration {
    ReconnectInitial
        .checked_mul(
            // Saturates: a factor past the limit yields the limit below.
            1u32.checked_shl(Failures.saturating_sub(1))
                .unwrap_or(u32::MAX),
        )
        .map_or(ReconnectLimit, |Delay| Delay.min(ReconnectLimit))
}
pub struct Observer {
    Client: ClientPort,
    Projection: Projection,
    Subscription: Option<Subscription>,
    /// Connection failures since a stream last delivered a frame.
    Failures: u32,
    /// Snapshot reloads since the last accepted event.
    Resets: u32,
}
impl Observer {
    pub fn New(Client: ClientPort, Session: &str, Cursor: u64) -> Self {
        Self {
            Client,
            Projection: Projection {
                Session: Session.into(),
                Cursor,
            },
            Subscription: None,
            Failures: 0,
            Resets: 0,
        }
    }
    pub async fn Next(&mut self) -> Result<Update> {
        loop {
            let Result: Result<Event> = async {
                if self.Subscription.is_none() {
                    self.Subscription = Some(
                        self.Client
                            .Events(&self.Projection.Session, self.Projection.Cursor)
                            .await?,
                    );
                }
                self.Subscription
                    .as_mut()
                    .expect("Subscription")
                    .Next()
                    .await?
                    .ok_or_else(|| Failure::New("Connection.Stream", "Event stream disconnected"))
            }
            .await;
            let Error = match Result {
                Ok(Event) => match self.Projection.Accept(&Event) {
                    Ok(true) => {
                        self.Failures = 0;
                        self.Resets = 0;
                        return Ok(Update::Event(Event));
                    }
                    Ok(false) => continue,
                    Err(Error) => Error,
                },
                Err(Error) => Error,
            };
            // A stream proves itself by delivering a frame, an event or a
            // keep-alive; a connection that opens and closes at once does not.
            if self
                .Subscription
                .take()
                .is_some_and(|Subscription| Subscription.Received())
            {
                self.Failures = 0;
            }
            if ["Events.Gap", "Events.ResetRequired"].contains(&Error.Code.as_str()) {
                self.Resets += 1;
                if self.Resets > ResetLimit {
                    return Err(Failure::New(
                        "Connection.Stream",
                        "Repeated event recovery failure",
                    ));
                }
                let Snapshot = self
                    .Client
                    .Request(Command::Session(SessionCommand::Snapshot(
                        self.Projection.Session.clone(),
                    )))
                    .await?;
                self.Projection.Cursor = ValidateSnapshot(&Snapshot, &self.Projection.Session)?;
                return Ok(Update::Snapshot(Snapshot));
            }
            if !Error.Disconnected() {
                return Err(Error);
            }
            // A lost connection is retried without limit; only the delay grows.
            self.Failures = self.Failures.saturating_add(1);
            tokio::time::sleep(ReconnectDelay(self.Failures)).await;
            return Ok(Update::Reconnecting);
        }
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    #[test]
    fn ReconnectionDelayDoublesUpToItsLimit() {
        let Delays: Vec<_> = [1, 2, 3, 7, 8, 9, 33, u32::MAX]
            .map(ReconnectDelay)
            .iter()
            .map(Duration::as_millis)
            .collect();
        assert_eq!(Delays, [250, 500, 1000, 16000, 30000, 30000, 30000, 30000]);
    }
}
