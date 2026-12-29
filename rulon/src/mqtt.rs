//! MQTT client
//!
//! Makes devices available to Home Assistant, which discovers them and gets
//! their state. Devices do not need the connection.
//!
//! Serves the topics of `kbus_mqtt_bridge` for channels that no device uses.
//! The outputs behind these topics have no other control, so they are turned
//! off when the connection is lost. After connecting, retained messages set
//! them again.

use std::{collections::BTreeSet, convert::Infallible, time::Duration};

use anyhow::{Context, bail};
use rumqttc::v5::{
    AsyncClient, Event, EventLoop, MqttOptions,
    mqttbytes::{
        QoS, matches,
        v5::{Filter, LastWill, Packet, RetainForwardRule, SubscribeReasonCode},
    },
};
use tokio::{
    pin, select,
    sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    time::sleep,
};
use tokio_stream::StreamExt;
use tracing::{debug, info, warn};

use self::{
    devices::DeviceState,
    legacy::InputMessages,
    retained::RetainedPublisher,
    topics::{DISCOVERY_FILTER, DeviceTopics, HOME_ASSISTANT_STATUS, Topics},
};
use crate::{
    app::App,
    config::{ControllerConfig, CoverConfig, DeviceConfig, LightConfig, MqttConfig, SwitchConfig},
    devices::switches::SwitchRequest,
};

mod devices;
mod legacy;
mod retained;
#[cfg(test)]
mod tests;
mod topics;

/// How often an idle connection is checked. A broker that disappears without
/// closing the connection is noticed after at most twice this time.
const KEEP_ALIVE: Duration = Duration::from_secs(30);

/// Delay before the next attempt to connect
const RETRY_DELAY: Duration = Duration::from_secs(3);

/// How many requests may wait for the connection
const REQUEST_CAPACITY: usize = 10;

/// The largest accepted packet in bytes. The broker does not send larger ones.
/// In MQTT 3 it would send them, and the client would have to disconnect. A
/// retained message would then break every new connection.
const MAX_PACKET_SIZE: u32 = 10 * 1024;

/// Payloads that Home Assistant uses by default for the availability
const ONLINE: &str = "online";
const OFFLINE: &str = "offline";

/// Information from the broker that affects retained messages
enum News {
    /// The broker has a description of this device.
    Found(DeviceTopics),
    /// Home Assistant has connected to the broker.
    HomeAssistantConnected,
}

fn options(controller: ControllerConfig, config: MqttConfig) -> MqttOptions {
    let status = Topics::new(&controller.id).status();
    let mut options = MqttOptions::new(controller.id, config.host, config.port);
    // The broker publishes it when the connection ends, also if the process
    // exits, because Rulon never says goodbye.
    options.set_last_will(LastWill::new(status, OFFLINE, QoS::AtLeastOnce, true, None));
    options.set_keep_alive(KEEP_ALIVE);
    options.set_max_packet_size(Some(MAX_PACKET_SIZE));
    if let Some(login) = config.login {
        options.set_credentials(login.username, login.password.0);
    }
    options
}

/// Connects to the broker.
///
/// Each connection has a new client. The queue of a used one may hold input
/// changes from before the connection was lost and would send them too late.
async fn connect(options: MqttOptions) -> Result<(AsyncClient, EventLoop), anyhow::Error> {
    let (client, mut event_loop) = AsyncClient::new(options, REQUEST_CAPACITY);
    // The first event means that the broker has accepted the connection.
    event_loop.poll().await?;
    Ok((client, event_loop))
}

/// Publishes the active inputs and then all changes of inputs.
async fn publish_inputs(
    client: &AsyncClient,
    legacy_prefix: &str,
    app: &App,
) -> Result<Infallible, anyhow::Error> {
    let mut messages = InputMessages::new(legacy_prefix);
    let snapshots = app.snapshots();
    pin!(snapshots);
    while let Some(snapshot) = snapshots.next().await {
        for (topic, payload) in messages.next(&snapshot) {
            debug!(topic, payload, "Publishing");
            client
                .publish(topic, QoS::AtLeastOnce, false, payload)
                .await
                .context("failed to publish an input")?;
        }
    }
    bail!("the application has stopped")
}

/// Returns the topic and the payload of each retained message about devices.
fn device_messages(topics: &Topics, app: &App) -> impl Iterator<Item = (String, String)> {
    let lights = app.lights().flat_map(|light| {
        let state = DeviceState::Switched(light.on);
        devices::messages(topics, &light.config.settings(), state)
    });
    let switches = app.switches().flat_map(|switch| {
        let state = DeviceState::Switched(switch.on);
        devices::messages(topics, &switch.config.settings(), state)
    });
    let covers = app.covers().flat_map(|cover| {
        let state = DeviceState::Moving(cover.motion);
        devices::messages(topics, &cover.config.settings(), state)
    });
    lights.chain(switches).chain(covers)
}

/// Publishes all devices and then their changes.
///
/// `known` contains the topics of retained messages that the broker may have.
async fn publish_devices(
    mut publisher: RetainedPublisher,
    topics: &Topics,
    app: &App,
    known: &mut BTreeSet<String>,
    mut news: UnboundedReceiver<News>,
) -> Result<Infallible, anyhow::Error> {
    publisher
        .publish_all(device_messages(topics, app), known)
        .await?;
    // Home Assistant may send commands from now on.
    publisher.publish(&topics.status(), ONLINE).await?;

    let changes = app.changes();
    pin!(changes);
    loop {
        select! {
            change = changes.next() => change.context("the application has stopped")?,
            Some(news) = news.recv() => match news {
                News::Found(device) => {
                    known.extend([
                        device.discovery,
                        device.availability,
                        device.state,
                        device.power,
                    ]);
                }
                // It may have missed the removal of a device.
                News::HomeAssistantConnected => publisher.repeat(),
            },
        }
        publisher
            .publish_all(device_messages(topics, app), known)
            .await?;
    }
}

/// Executes the command from a message.
fn execute(
    app: &App,
    topics: &Topics,
    legacy_prefix: &str,
    topic: &str,
    payload: &[u8],
) -> Result<(), anyhow::Error> {
    if let Some((class, id)) = topics.parse_command(topic) {
        let invalid = "invalid payload";
        match class {
            LightConfig::CLASS => {
                let on = devices::parse_state(payload).context(invalid)?;
                app.set_light(id, on)?;
            }
            SwitchConfig::CLASS => {
                let on = devices::parse_state(payload).context(invalid)?;
                let request = if on {
                    // A thermostat and a person look the same here.
                    SwitchRequest::On {
                        override_pause: false,
                    }
                } else {
                    SwitchRequest::Off
                };
                app.set_switch(id, request)?;
            }
            CoverConfig::CLASS => {
                let action = devices::parse_action(payload).context(invalid)?;
                app.control_cover(id, action)?;
            }
            _ => bail!("unknown class {class:?}"),
        }
    } else if let Some((number, value)) = legacy::parse_command(legacy_prefix, topic, payload) {
        app.set_free_output(number, value)?;
    } else {
        bail!("invalid topic or payload");
    }
    Ok(())
}

/// Keeps the connection running and executes received commands.
///
/// Sends news about devices instead of publishing a response, which could wait
/// forever, because only this function empties the queue of the client.
async fn receive(
    mut event_loop: EventLoop,
    legacy_prefix: &str,
    topics: &Topics,
    app: &App,
    news: UnboundedSender<News>,
) -> Result<Infallible, anyhow::Error> {
    loop {
        match event_loop.poll().await? {
            Event::Incoming(Packet::Publish(message)) => {
                let Ok(topic) = str::from_utf8(&message.topic) else {
                    let topic = message.topic.escape_ascii().to_string();
                    warn!(topic, "Ignoring an MQTT message with a malformed topic");
                    continue;
                };
                // The receiver of news lives as long as the connection.
                if topic == HOME_ASSISTANT_STATUS {
                    if message.payload == ONLINE {
                        let _ = news.send(News::HomeAssistantConnected);
                    }
                    continue;
                }
                if matches(topic, DISCOVERY_FILTER) {
                    if let Some(device) = topics.parse_discovery(topic, &message.payload) {
                        let _ = news.send(News::Found(device));
                    }
                    continue;
                }
                let payload = message.payload.escape_ascii().to_string();
                debug!(topic, payload, retained = message.retain, "Received");
                if let Err(err) = execute(app, topics, legacy_prefix, topic, &message.payload) {
                    warn!(topic, payload, error = %err, "Ignoring an MQTT message");
                }
            }
            Event::Incoming(Packet::SubAck(ack)) => {
                for code in ack.return_codes {
                    if !matches!(code, SubscribeReasonCode::Success(_)) {
                        bail!("the broker rejected the subscription: {code:?}");
                    }
                }
            }
            _ => {}
        }
    }
}

/// Uses the connection until it fails.
async fn serve(
    client: AsyncClient,
    event_loop: EventLoop,
    legacy_prefix: &str,
    topics: &Topics,
    known: &mut BTreeSet<String>,
    app: &App,
) -> Result<Infallible, anyhow::Error> {
    let filters = [
        Filter::new(format!("{legacy_prefix}/output/+"), QoS::ExactlyOnce),
        Filter {
            // An old command must not turn on a device after each connection.
            retain_forward_rule: RetainForwardRule::Never,
            ..Filter::new(topics.device("+", "+").command, QoS::AtLeastOnce)
        },
        Filter {
            nolocal: true,
            ..Filter::new(DISCOVERY_FILTER, QoS::AtLeastOnce)
        },
        Filter::new(HOME_ASSISTANT_STATUS, QoS::AtLeastOnce),
    ];
    client
        .subscribe_many(filters)
        .await
        .context("failed to subscribe")?;
    let publisher = RetainedPublisher::new(client.clone());
    let (news_tx, news) = unbounded_channel();
    // No future may be cancelled while the connection works.
    select! {
        result = receive(event_loop, legacy_prefix, topics, app, news_tx) => result,
        result = publish_inputs(&client, legacy_prefix, app) => result,
        result = publish_devices(publisher, topics, app, known, news) => result,
    }
}

/// Connects to the broker, again after each failure, until the application
/// exits.
pub async fn run(controller: ControllerConfig, config: MqttConfig, app: App) {
    let legacy_prefix = config.legacy_prefix.clone();
    let topics = Topics::new(&controller.id);
    let mut known = BTreeSet::new();
    let broker = format!("{}:{}", config.host, config.port);
    let options = options(controller, config);
    let mut failure_logged = false;
    loop {
        match connect(options.clone()).await {
            Ok((client, event_loop)) => {
                info!(broker, "Connected to MQTT broker");
                failure_logged = false;
                let Err(err) = serve(
                    client,
                    event_loop,
                    &legacy_prefix,
                    &topics,
                    &mut known,
                    &app,
                )
                .await;
                if app.turn_off_free_outputs().is_err() {
                    // The bus loop has ended, so nothing is left to control.
                    return;
                }
                warn!(broker, error = format!("{err:#}"), "MQTT connection lost");
            }
            // One message is enough for a broker that is off for a long time.
            Err(err) if !failure_logged => {
                warn!(
                    broker,
                    error = format!("{err:#}"),
                    "Failed to connect to MQTT broker, will keep trying"
                );
                failure_logged = true;
            }
            Err(err) => {
                debug!(
                    broker,
                    error = format!("{err:#}"),
                    "Failed to connect to MQTT broker"
                );
            }
        }
        sleep(RETRY_DELAY).await;
    }
}
