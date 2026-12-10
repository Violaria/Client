//! UI-independent durable observation. Cancellation drops the current subscription.
use crate::{
    ports::{ClientPort, Command, SessionCommand, Subscription},
    transport::{Failure, Projection, Result, validateSnapshot},
};
use armillaryProtocol::Event;
use serde_json::Value;
use std::time::Duration;
pub enum Update {
    Event(Event),
    Snapshot(Value),
    Reconnecting,
}
/// First delay before reconnecting; each further consecutive failure doubles it.
pub const RECONNECT_INITIAL: Duration =
    Duration::from_millis(armillaryProtocol::LIMIT_RECONNECT_INITIAL_MILLISECONDS);
/// Longest delay between reconnection attempts.
pub const RECONNECT_LIMIT: Duration =
    Duration::from_millis(armillaryProtocol::LIMIT_RECONNECT_LIMIT_MILLISECONDS);
/// Consecutive snapshot reloads without an accepted event before observation fails.
const RESET_LIMIT: u32 = 3;

/// Delay before the next attempt after `failures` consecutive connection failures.
pub fn reconnectDelay(failures: u32) -> Duration {
    RECONNECT_INITIAL
        .checked_mul(
            // Saturates: a factor past the limit yields the limit below.
            1u32.checked_shl(failures.saturating_sub(1))
                .unwrap_or(u32::MAX),
        )
        .map_or(RECONNECT_LIMIT, |delay| delay.min(RECONNECT_LIMIT))
}
pub struct Observer {
    client: ClientPort,
    projection: Projection,
    subscription: Option<Subscription>,
    /// Connection failures since a stream last delivered a frame.
    failures: u32,
    /// Snapshot reloads since the last accepted event.
    resets: u32,
}
impl Observer {
    pub fn new(client: ClientPort, session: &str, cursor: u64) -> Self {
        Self {
            client,
            projection: Projection {
                session: session.into(),
                cursor,
            },
            subscription: None,
            failures: 0,
            resets: 0,
        }
    }
    pub async fn next(&mut self) -> Result<Update> {
        loop {
            let result: Result<Event> = async {
                if self.subscription.is_none() {
                    self.subscription = Some(
                        self.client
                            .events(&self.projection.session, self.projection.cursor)
                            .await?,
                    );
                }
                self.subscription
                    .as_mut()
                    .expect("Subscription")
                    .next()
                    .await?
                    .ok_or_else(|| Failure::new("connection.stream", "Event stream disconnected"))
            }
            .await;
            let error = match result {
                Ok(event) => match self.projection.accept(&event) {
                    Ok(true) => {
                        self.failures = 0;
                        self.resets = 0;
                        return Ok(Update::Event(event));
                    }
                    Ok(false) => continue,
                    Err(error) => error,
                },
                Err(error) => error,
            };
            // A stream proves itself by delivering a frame, an event or a
            // keep-alive; a connection that opens and closes at once does not.
            if self
                .subscription
                .take()
                .is_some_and(|subscription| subscription.received())
            {
                self.failures = 0;
            }
            if ["events.gap", "events.resetRequired"].contains(&error.code.as_str()) {
                self.resets += 1;
                if self.resets > RESET_LIMIT {
                    return Err(Failure::new(
                        "connection.stream",
                        "Repeated event recovery failure",
                    ));
                }
                let snapshot = self
                    .client
                    .request(Command::Session(SessionCommand::Snapshot(
                        self.projection.session.clone(),
                    )))
                    .await?;
                self.projection.cursor = validateSnapshot(&snapshot, &self.projection.session)?;
                return Ok(Update::Snapshot(snapshot));
            }
            if !error.disconnected() {
                return Err(error);
            }
            // A lost connection is retried without limit; only the delay grows.
            self.failures = self.failures.saturating_add(1);
            tokio::time::sleep(reconnectDelay(self.failures)).await;
            return Ok(Update::Reconnecting);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reconnectionDelayDoublesUpToItsLimit() {
        let delays: Vec<_> = [1, 2, 3, 7, 8, 9, 33, u32::MAX]
            .map(reconnectDelay)
            .iter()
            .map(Duration::as_millis)
            .collect();
        assert_eq!(delays, [250, 500, 1000, 16000, 30000, 30000, 30000, 30000]);
    }
}
