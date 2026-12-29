//! Messages about devices of all classes

use serde_json::{Value, json};

use super::{
    OFFLINE, ONLINE,
    topics::{DeviceTopics, Topics},
};
use crate::{
    config::DeviceSettings,
    devices::covers::{CoverAction, Motion},
};

#[cfg(test)]
mod tests;

/// Payloads that Home Assistant uses by default for the state and commands
const ON: &str = "ON";
const OFF: &str = "OFF";
const OPEN: &str = "OPEN";
const CLOSE: &str = "CLOSE";
const STOP: &str = "STOP";
const OPENING: &str = "opening";
const CLOSING: &str = "closing";

/// Payload that makes the state unknown in Home Assistant
const UNKNOWN: &str = "None";

/// Current state of a device
#[derive(Debug, Clone, Copy)]
pub enum DeviceState {
    /// True for a light or a switch that is on
    Switched(bool),
    /// Movement of a cover
    Moving(Motion),
}

impl DeviceState {
    /// Returns the payload of the state.
    ///
    /// The state of a stopped cover is unknown, because its position is. Home
    /// Assistant could change `stopped` to closed, also halfway, and would then
    /// block the button that closes.
    fn payload(self) -> &'static str {
        match self {
            DeviceState::Switched(true) => ON,
            DeviceState::Switched(false) => OFF,
            DeviceState::Moving(Motion::Opening) => OPENING,
            DeviceState::Moving(Motion::Closing) => CLOSING,
            DeviceState::Moving(Motion::Stopped) => UNKNOWN,
        }
    }
}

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

/// Reads the requested action of a cover from the payload of a command.
pub fn parse_action(payload: &[u8]) -> Option<CoverAction> {
    if payload == OPEN.as_bytes() {
        Some(CoverAction::Open)
    } else if payload == CLOSE.as_bytes() {
        Some(CoverAction::Close)
    } else if payload == STOP.as_bytes() {
        Some(CoverAction::Stop)
    } else {
        None
    }
}

/// Returns the topic and the payload of each retained message about a device.
pub fn messages(
    topics: &Topics,
    device: &DeviceSettings,
    state: DeviceState,
) -> impl Iterator<Item = (String, String)> + use<> {
    let device_topics = topics.device(device.class, device.id);
    let discovery = discovery(&topics.status(), &device_topics, device, state);
    let availability = if device.enabled { ONLINE } else { OFFLINE };
    let power = device.total_power().map(|power| {
        let is_on = matches!(state, DeviceState::Switched(true));
        let power = if is_on { power } else { 0.0 };
        (device_topics.power, power.to_string())
    });
    [
        (device_topics.discovery, discovery),
        (device_topics.availability, availability.to_owned()),
        (device_topics.state, state.payload().to_owned()),
    ]
    .into_iter()
    .chain(power)
}

/// Describes a device to Home Assistant, which adds it with its entities.
///
/// Home Assistant has a platform with the same name for each class. The state
/// only selects the payloads, so the description does not change with it.
fn discovery(
    status_topic: &str,
    topics: &DeviceTopics,
    device: &DeviceSettings,
    state: DeviceState,
) -> String {
    let DeviceSettings { class, id, .. } = device;
    let mut control = json!({
        "platform": class,
        "unique_id": topics.unique_id,
        "default_entity_id": format!("{class}.{id}"),
        // The entity has only the name of the device.
        "name": null,
        "command_topic": topics.command,
        "state_topic": topics.state,
    });
    match state {
        DeviceState::Switched(_) => {
            control["payload_on"] = json!(ON);
            control["payload_off"] = json!(OFF);
        }
        DeviceState::Moving(_) => {
            control["payload_open"] = json!(OPEN);
            control["payload_close"] = json!(CLOSE);
            control["payload_stop"] = json!(STOP);
            control["state_opening"] = json!(OPENING);
            control["state_closing"] = json!(CLOSING);
        }
    }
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
            (*class): control,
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
