//! Topics of the controller and its devices

use super::lights;

#[cfg(test)]
mod tests;

/// Topic where Home Assistant announces `online` after it has connected to the
/// broker and subscribed to discovery
pub const HOME_ASSISTANT_STATUS: &str = "homeassistant/status";

/// Topics where Home Assistant discovers devices, also those of other programs
pub const DISCOVERY_FILTER: &str = "homeassistant/device/+/config";

/// Classes of devices that Home Assistant can discover. The name of a class must
/// not contain an underscore, which separates it from the identifier.
const CLASSES: [&str; 1] = [lights::CLASS];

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

    /// Returns the topics of a device.
    pub fn device(&self, class: &str, id: &str) -> DeviceTopics {
        let unique_id = format!("{}_{class}_{id}", self.controller);
        let topic = |name| format!("{}/{class}/{id}/{name}", self.controller);
        DeviceTopics {
            discovery: format!("homeassistant/device/{unique_id}/config"),
            unique_id,
            availability: topic("availability"),
            state: topic("state"),
            command: topic("set"),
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

    /// Reads the class and the identifier of a device from a discovery topic.
    ///
    /// Returns `None` for a device of another program or controller. An unknown
    /// class may be a part of the name of another controller.
    pub fn parse_discovery<'a>(&self, topic: &'a str) -> Option<(&'a str, &'a str)> {
        topic
            .strip_prefix("homeassistant/device/")?
            .strip_suffix("/config")?
            .strip_prefix(&self.controller)?
            .strip_prefix('_')?
            .split_once('_')
            .filter(|(class, _)| CLASSES.contains(class))
    }
}
