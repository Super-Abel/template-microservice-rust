//! RabbitMQ adapter. The channel is in confirm mode: without `confirm_select`, awaiting a
//! publish resolves at once with `NotRequested` and proves nothing.

use async_trait::async_trait;
use kit_core::{dependency_unavailable, DomainError};
use kit_messaging::EXCHANGE;
use lapin::options::{BasicPublishOptions, ConfirmSelectOptions, ExchangeDeclareOptions};
use lapin::publisher_confirm::Confirmation;
use lapin::types::FieldTable;
use lapin::{BasicProperties, Channel, Connection, ConnectionProperties, ExchangeKind};
use tokio::sync::Mutex;

use application::{PendingEvent, Publisher};

const PERSISTENT: u8 = 2;

/// One channel, opened on the first publish and reused. A relay that reconnects per event
/// turns a broker blip into a storm of handshakes. A failed publish drops it, because a
/// closed lapin channel never recovers.
pub struct LapinPublisher {
    url: String,
    channel: Mutex<Option<Channel>>,
}

impl LapinPublisher {
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            channel: Mutex::new(None),
        }
    }
}

#[async_trait]
impl Publisher for LapinPublisher {
    async fn publish(&self, event: &PendingEvent) -> Result<(), DomainError> {
        let mut guard = self.channel.lock().await;
        if guard.is_none() {
            *guard = Some(open_channel(&self.url).await?);
        }
        let channel = guard.as_ref().expect("channel just opened");
        let outcome = send(channel, event).await;
        if outcome.is_err() {
            *guard = None;
        }
        outcome
    }
}

async fn send(channel: &Channel, event: &PendingEvent) -> Result<(), DomainError> {
    let confirmation = channel
        .basic_publish(
            EXCHANGE,
            &event.event_type,
            BasicPublishOptions::default(),
            event.payload.as_bytes(),
            // The message id is the outbox row id: a consumer that stores it in its
            // inbox cannot be fooled by a redelivery after a lost confirm.
            BasicProperties::default()
                .with_message_id(event.id.clone().into())
                .with_delivery_mode(PERSISTENT),
        )
        .await
        .map_err(|_| dependency_unavailable())?
        .await
        .map_err(|_| dependency_unavailable())?;
    accepted(&confirmation)
}

/// Only an ack lets the relay stamp the row.
pub(crate) fn accepted(confirmation: &Confirmation) -> Result<(), DomainError> {
    match confirmation {
        Confirmation::Ack(_) => Ok(()),
        Confirmation::Nack(_) | Confirmation::NotRequested => Err(dependency_unavailable()),
    }
}

async fn open_channel(url: &str) -> Result<Channel, DomainError> {
    let connection = Connection::connect(url, ConnectionProperties::default())
        .await
        .map_err(|_| dependency_unavailable())?;
    let channel = connection
        .create_channel()
        .await
        .map_err(|_| dependency_unavailable())?;
    channel
        .exchange_declare(
            EXCHANGE,
            ExchangeKind::Topic,
            ExchangeDeclareOptions {
                durable: true,
                ..Default::default()
            },
            FieldTable::default(),
        )
        .await
        .map_err(|_| dependency_unavailable())?;
    channel
        .confirm_select(ConfirmSelectOptions::default())
        .await
        .map_err(|_| dependency_unavailable())?;
    Ok(channel)
}
