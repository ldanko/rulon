//! Messages about devices of all classes

use serde_json::{Value, json};

use super::{
    OFFLINE, ONLINE,
    topics::{DeviceTopics, Topics},
};
use crate::config::DeviceSettings;

#[cfg(test)]
mod tests;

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

/// Returns the topic and the payload of each retained message about a device.
pub fn messages(
    topics: &Topics,
    device: &DeviceSettings,
    on: bool,
) -> impl Iterator<Item = (String, String)> + use<> {
    let device_topics = topics.device(device.class, device.id);
    let discovery = discovery(&topics.status(), &device_topics, device);
    let availability = if device.enabled { ONLINE } else { OFFLINE };
    let state = if on { ON } else { OFF };
    let power = device.total_power().map(|power| {
        let power = if on { power } else { 0.0 };
        (device_topics.power, power.to_string())
    });
    [
        (device_topics.discovery, discovery),
        (device_topics.availability, availability.to_owned()),
        (device_topics.state, state.to_owned()),
    ]
    .into_iter()
    .chain(power)
}

/// Describes a device to Home Assistant, which adds it with its entities.
///
/// Home Assistant has a platform with the same name for each class.
fn discovery(status_topic: &str, topics: &DeviceTopics, device: &DeviceSettings) -> String {
    let DeviceSettings { class, id, .. } = device;
    let mut discovery = json!({
        "device": {
            "identifiers": topics.unique_id,
            "name": device.name,
        },
        "origin": {
            "name": env!("CARGO_PKG_NAME"),
            "sw_version": env!("CARGO_PKG_VERSION"),
        },
        "components": {
            (*class): {
                "platform": class,
                "unique_id": topics.unique_id,
                "default_entity_id": format!("{class}.{id}"),
                // The entity has only the name of the device.
                "name": null,
                "command_topic": topics.command,
                "state_topic": topics.state,
                "payload_on": ON,
                "payload_off": OFF,
            },
            "power": power_sensor(topics, device),
        },
        "availability": [
            { "topic": status_topic },
            { "topic": topics.availability },
        ],
        "availability_mode": "all",
        "qos": 1,
    });
    if let Some(area) = device.area {
        discovery["device"]["suggested_area"] = json!(area);
    }
    discovery.to_string()
}

/// Describes the power of a device to Home Assistant.
///
/// Only the platform means that there is no such sensor. Home Assistant then
/// removes the previous one, which it would keep if the description was missing.
fn power_sensor(topics: &DeviceTopics, device: &DeviceSettings) -> Value {
    if device.power_watts.is_none() {
        return json!({ "platform": "sensor" });
    }
    // Without a name Home Assistant uses the device class in its own language.
    json!({
        "platform": "sensor",
        "unique_id": format!("{}_power", topics.unique_id),
        "default_entity_id": format!("sensor.{}_{}_power", device.class, device.id),
        "device_class": "power",
        "state_class": "measurement",
        "unit_of_measurement": "W",
        "state_topic": topics.power,
    })
}
