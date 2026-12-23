//! Messages about lights

use serde_json::{Value, json};

use super::{
    OFFLINE, ONLINE,
    topics::{DeviceTopics, Topics},
};
use crate::devices::lights::LightState;

#[cfg(test)]
mod tests;

/// Class of the device in topics and identifiers
pub const CLASS: &str = "light";

/// Payloads that Home Assistant uses by default for the state and commands
const ON: &str = "ON";
const OFF: &str = "OFF";

/// Reads the requested state from the payload of a command.
pub fn parse_state(payload: &[u8]) -> Option<bool> {
    if payload == ON.as_bytes() {
        Some(true)
    } else if payload == OFF.as_bytes() {
        Some(false)
    } else {
        None
    }
}

/// Returns the topic and the payload of each retained message about a light.
pub fn messages(
    topics: &Topics,
    light: &LightState,
) -> impl Iterator<Item = (String, String)> + use<> {
    let light_topics = topics.device(CLASS, &light.config.id);
    let discovery = discovery(&topics.status(), &light_topics, light);
    let availability = if light.config.enabled {
        ONLINE
    } else {
        OFFLINE
    };
    let state = if light.on { ON } else { OFF };
    let power = light.config.total_power().map(|power| {
        let power = if light.on { power } else { 0.0 };
        (light_topics.power, power.to_string())
    });
    [
        (light_topics.discovery, discovery),
        (light_topics.availability, availability.to_owned()),
        (light_topics.state, state.to_owned()),
    ]
    .into_iter()
    .chain(power)
}

/// Describes a light to Home Assistant, which creates a device from it.
fn discovery(status_topic: &str, topics: &DeviceTopics, light: &LightState) -> String {
    let mut discovery = json!({
        "device": {
            "identifiers": topics.unique_id,
            "name": light.config.name,
        },
        "origin": {
            "name": env!("CARGO_PKG_NAME"),
            "sw_version": env!("CARGO_PKG_VERSION"),
        },
        "components": {
            "light": {
                "platform": "light",
                "unique_id": topics.unique_id,
                "default_entity_id": format!("light.{}", light.config.id),
                // The entity has only the name of the device.
                "name": null,
                "command_topic": topics.command,
                "state_topic": topics.state,
                "payload_on": ON,
                "payload_off": OFF,
            },
            "power": power_sensor(topics, light),
        },
        "availability": [
            { "topic": status_topic },
            { "topic": topics.availability },
        ],
        "availability_mode": "all",
        "qos": 1,
    });
    if let Some(area) = &light.config.area {
        discovery["device"]["suggested_area"] = json!(area);
    }
    discovery.to_string()
}

/// Describes the power of a light to Home Assistant.
///
/// Only the platform means that there is no such sensor. Home Assistant then
/// removes the previous one, which it would keep if the description was missing.
fn power_sensor(topics: &DeviceTopics, light: &LightState) -> Value {
    if light.config.power_watts.is_none() {
        return json!({ "platform": "sensor" });
    }
    // Without a name Home Assistant uses the device class in its own language.
    json!({
        "platform": "sensor",
        "unique_id": format!("{}_power", topics.unique_id),
        "default_entity_id": format!("sensor.{CLASS}_{}_power", light.config.id),
        "device_class": "power",
        "state_class": "measurement",
        "unit_of_measurement": "W",
        "state_topic": topics.power,
    })
}
