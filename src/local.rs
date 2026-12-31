//! A client inside the broker's own process, without a connection
//!
//! For a program that embeds the broker and has something to say on it, such as its
//! health status, even while the broker stops.

use crate::mqtt::Mqtt;
use crate::mqtt::TopicError;
use crate::server::ClientHandle;
use crate::server::Outbound;
use crate::server::Subscription;
use bytes::Bytes;
use std::sync::Arc;
use tokio::sync::mpsc;

/// The topic, or topic filter, is not a valid one
#[derive(Debug, thiserror::Error)]
#[error("{topic:?}: {reason}")]
pub struct InvalidTopic {
    topic: String,
    reason: TopicError,
}

impl InvalidTopic {
    fn new(topic: &str, reason: TopicError) -> Self {
        InvalidTopic {
            topic: topic.to_string(),
            reason,
        }
    }
}

/// Publishes and subscribes as an MQTT client would; see
/// [RunningBroker::local_client](crate::RunningBroker::local_client)
#[derive(Clone)]
pub struct LocalClient {
    mqtt: Arc<Mqtt>,
    id: u64,
}

impl LocalClient {
    pub(crate) fn new(mqtt: Arc<Mqtt>) -> Self {
        let id = mqtt.broker().next_client_id();
        LocalClient { mqtt, id }
    }

    /// Publishes to MQTT and NATS subscribers and streams; the message is kept for later
    /// subscribers if `retain` is set. It does not wait for subscribers to receive it.
    pub fn publish(
        &self,
        topic: &str,
        payload: impl Into<Bytes>,
        qos: u8,
        retain: bool,
    ) -> Result<(), InvalidTopic> {
        self.mqtt
            .publish_own(topic, payload.into(), qos.min(2), retain, self.id)
            .map_err(|err| InvalidTopic::new(topic, err))
    }

    /// Receives what is published on these topic filters from now on, but not what is
    /// retained. New messages are dropped while `capacity` of them wait to be received.
    pub fn subscribe(
        &self,
        filters: &[impl AsRef<str>],
        capacity: usize,
    ) -> Result<LocalSubscription, InvalidTopic> {
        let (tx, messages) = mpsc::channel(capacity.max(1));
        let handle = ClientHandle::new(self.id, tx, true);
        // Unsubscribes from what it has when a filter is not valid
        let mut subscription = LocalSubscription {
            mqtt: self.mqtt.clone(),
            subscriptions: Vec::new(),
            messages,
        };
        for filter in filters {
            let filter = filter.as_ref();
            let subscriptions = self
                .mqtt
                .subscribe_own(filter, &handle)
                .map_err(|err| InvalidTopic::new(filter, err))?;
            subscription.subscriptions.extend(subscriptions);
        }
        Ok(subscription)
    }

    /// Whether any client, MQTT or NATS, is subscribed to this topic
    pub fn has_subscribers(&self, topic: &str) -> bool {
        self.mqtt.has_subscribers(topic)
    }

    /// The payload that is retained on this topic
    pub fn retained(&self, topic: &str) -> Option<Bytes> {
        self.mqtt.retained_payload(topic)
    }
}

/// The messages of [LocalClient::subscribe], until it is dropped
pub struct LocalSubscription {
    mqtt: Arc<Mqtt>,
    subscriptions: Vec<Arc<Subscription>>,
    messages: mpsc::Receiver<Outbound>,
}

/// A message received by a [LocalSubscription]
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct LocalMessage {
    pub topic: String,
    pub payload: Bytes,
}

impl LocalMessage {
    fn new(out: Outbound) -> Self {
        let topic = crate::mqtt::subject_to_topic(&out.msg.subject);
        LocalMessage {
            topic: String::from_utf8_lossy(&topic).into_owned(),
            payload: out.msg.payload.clone(),
        }
    }
}

impl LocalSubscription {
    /// The next message. Nothing is lost if this is cancelled.
    pub async fn recv(&mut self) -> Option<LocalMessage> {
        self.messages.recv().await.map(LocalMessage::new)
    }

    /// The next message if it is there already
    pub fn try_recv(&mut self) -> Option<LocalMessage> {
        self.messages.try_recv().ok().map(LocalMessage::new)
    }
}

impl Drop for LocalSubscription {
    fn drop(&mut self) {
        for subscription in &self.subscriptions {
            self.mqtt.broker().remove_subscription(subscription);
        }
    }
}
