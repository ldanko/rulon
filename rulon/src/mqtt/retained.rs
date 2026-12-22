//! Retained messages about devices

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Context;
use rumqttc::v5::{AsyncClient, mqttbytes::QoS};
use tracing::debug;

#[cfg(test)]
mod tests;

/// Publishes retained messages during one connection.
pub struct RetainedPublisher {
    client: AsyncClient,
    /// Topics and payloads that the broker already has
    sent: BTreeMap<String, String>,
}

impl RetainedPublisher {
    /// Starts without any message at the broker, which may have lost its data.
    pub fn new(client: AsyncClient) -> RetainedPublisher {
        RetainedPublisher {
            client,
            sent: BTreeMap::new(),
        }
    }

    /// Forgets what has been sent, so that everything is published again.
    pub fn repeat(&mut self) {
        self.sent.clear();
    }

    /// Publishes a message, unless the broker already has it.
    ///
    /// # Errors
    ///
    /// Returns an error if the client has stopped.
    pub async fn publish(&mut self, topic: &str, payload: &str) -> Result<(), anyhow::Error> {
        if self.sent.get(topic).is_some_and(|sent| sent == payload) {
            return Ok(());
        }
        debug!(topic, payload, "Publishing");
        self.client
            .publish(topic, QoS::AtLeastOnce, true, payload.to_owned())
            .await
            .context("failed to publish a retained message")?;
        self.sent.insert(topic.to_owned(), payload.to_owned());
        Ok(())
    }

    /// Publishes the messages about all current devices and removes the other
    /// known ones.
    ///
    /// Removals come first, so that a device with a new identifier can take the
    /// name of the old one in Home Assistant. Topics stay in `known`, because
    /// the removal may have to be repeated.
    ///
    /// # Errors
    ///
    /// Returns an error if the client has stopped.
    pub async fn publish_all(
        &mut self,
        current: impl Iterator<Item = (String, String)>,
        known: &mut BTreeSet<String>,
    ) -> Result<(), anyhow::Error> {
        let current: BTreeMap<_, _> = current.collect();
        for topic in known.iter().filter(|topic| !current.contains_key(*topic)) {
            // An empty payload removes the message from the broker.
            self.publish(topic, "").await?;
        }
        for (topic, payload) in current {
            self.publish(&topic, &payload).await?;
            // The connection may end before the next message.
            known.insert(topic);
        }
        Ok(())
    }
}
