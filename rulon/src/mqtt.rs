//! MQTT client
//!
//! Serves the topics of `kbus_mqtt_bridge` for channels that no device uses.
//! The outputs behind these topics have no other control, so they are turned
//! off when the connection is lost. After connecting, retained messages set
//! them again.

use std::{convert::Infallible, time::Duration};

use anyhow::{Context, bail};
use rumqttc::v5::{
    AsyncClient, Event, EventLoop, MqttOptions,
    mqttbytes::{
        QoS,
        v5::{Packet, SubscribeReasonCode},
    },
};
use tokio::{pin, select, time::sleep};
use tokio_stream::StreamExt;
use tracing::{debug, info, warn};

use self::legacy::{InputMessages, parse_command};
use crate::{
    app::App,
    config::{ControllerConfig, MqttConfig},
};

mod legacy;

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

fn options(controller: ControllerConfig, config: MqttConfig) -> MqttOptions {
    let mut options = MqttOptions::new(controller.id, config.host, config.port);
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

/// Keeps the connection running and executes received commands.
async fn receive_commands(
    mut event_loop: EventLoop,
    legacy_prefix: &str,
    app: &App,
) -> Result<Infallible, anyhow::Error> {
    loop {
        match event_loop.poll().await? {
            Event::Incoming(Packet::Publish(message)) => {
                let Ok(topic) = str::from_utf8(&message.topic) else {
                    let topic = message.topic.escape_ascii().to_string();
                    warn!(topic, "Ignoring an MQTT message with a malformed topic");
                    continue;
                };
                let payload = message.payload.escape_ascii().to_string();
                debug!(topic, payload, retained = message.retain, "Received");
                let Some((number, value)) = parse_command(legacy_prefix, topic, &message.payload)
                else {
                    warn!(topic, payload, "Ignoring an invalid MQTT message");
                    continue;
                };
                if let Err(err) = app.set_free_output(number, value) {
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
    app: &App,
) -> Result<Infallible, anyhow::Error> {
    client
        .subscribe(format!("{legacy_prefix}/output/+"), QoS::ExactlyOnce)
        .await
        .context("failed to subscribe to outputs")?;
    // Neither future may be cancelled while the connection works.
    select! {
        result = receive_commands(event_loop, legacy_prefix, app) => result,
        result = publish_inputs(&client, legacy_prefix, app) => result,
    }
}

/// Connects to the broker, again after each failure, until the application
/// exits.
pub async fn run(controller: ControllerConfig, config: MqttConfig, app: App) {
    let legacy_prefix = config.legacy_prefix.clone();
    let broker = format!("{}:{}", config.host, config.port);
    let options = options(controller, config);
    let mut failure_logged = false;
    loop {
        match connect(options.clone()).await {
            Ok((client, event_loop)) => {
                info!(broker, "Connected to MQTT broker");
                failure_logged = false;
                let Err(err) = serve(client, event_loop, &legacy_prefix, &app).await;
                warn!(broker, error = format!("{err:#}"), "MQTT connection lost");
                if app.turn_off_free_outputs().is_err() {
                    // The bus loop has ended, so nothing is left to control.
                    return;
                }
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
