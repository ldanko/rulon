//! Topics of the controller and its devices

use serde_json::Value;

#[cfg(test)]
mod tests;

/// Topic where Home Assistant announces `online` after it has connected to the
/// broker and subscribed to discovery
pub const HOME_ASSISTANT_STATUS: &str = "homeassistant/status";

/// Topics where Home Assistant discovers devices, also those of other programs
pub const DISCOVERY_FILTER: &str = "homeassistant/device/+/config";

/// Topics of one controller.
#[derive(Debug, Clone)]
pub struct Topics {
    controller: String,
}

/// Topics of a device and its identifier in Home Assistant.
#[derive(Debug, PartialEq)]
pub struct DeviceTopics {
    /// Identifier in Home Assistant. It contains the class, because devices with
    /// equal identifiers become one.
    pub unique_id: String,
    /// Description of the device for Home Assistant
    pub discovery: String,
    pub availability: String,
    pub state: String,
    pub command: String,
    /// Power in watts
    pub power: String,
}

impl Topics {
    /// Creates the topics from the identifier of the controller.
    pub fn new(controller: &str) -> Topics {
        Topics {
            controller: controller.to_owned(),
        }
    }

    /// Returns the topic with the availability of the whole controller.
    pub fn status(&self) -> String {
        format!("{}/status", self.controller)
    }

    /// Returns the topics of a device. The name of a class must not contain an
    /// underscore, which separates it from the identifier.
    pub fn device(&self, class: &str, id: &str) -> DeviceTopics {
        let unique_id = format!("{}_{class}_{id}", self.controller);
        let topic = |name| format!("{}/{class}/{id}/{name}", self.controller);
        DeviceTopics {
            discovery: format!("homeassistant/device/{unique_id}/config"),
            unique_id,
            availability: topic("availability"),
            state: topic("state"),
            command: topic("set"),
            power: topic("power"),
        }
    }

    /// Reads the class and the identifier of a device from a topic with
    /// commands. Returns `None` for any other topic.
    pub fn parse_command<'a>(&self, topic: &'a str) -> Option<(&'a str, &'a str)> {
        topic
            .strip_prefix(&self.controller)?
            .strip_prefix('/')?
            .strip_suffix("/set")?
            .split_once('/')
    }

    /// Recognizes a device of this controller by its discovery message.
    ///
    /// Returns `None` for a device of another program or controller. The topic
    /// is not enough, because `rulon_light_light_kitchen` may belong to `rulon`
    /// or to `rulon_light`. The description contains topics with slashes, which
    /// identifiers cannot have.
    pub fn parse_discovery(&self, topic: &str, description: &[u8]) -> Option<DeviceTopics> {
        let (class, id) = topic
            .strip_prefix("homeassistant/device/")?
            .strip_suffix("/config")?
            .strip_prefix(&self.controller)?
            .strip_prefix('_')?
            .split_once('_')?;
        let device = self.device(class, id);
        let description: Value = serde_json::from_slice(description).ok()?;
        description["availability"]
            .as_array()?
            .iter()
            .any(|availability| availability["topic"] == device.availability)
            .then_some(device)
    }
}
