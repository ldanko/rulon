//! Devices

use std::{mem, sync::Arc};

use kbus::ProcessDataView;

use self::lights::Lights;
use crate::config::{DevicesConfig, LightConfig};

mod button;
pub mod lights;
#[cfg(test)]
mod tests;

/// Local control of all devices.
#[derive(Debug, Clone, PartialEq)]
pub struct Devices {
    config: Arc<DevicesConfig>,
    lights: Lights,
}

impl Devices {
    /// Creates the devices from a checked configuration.
    pub fn new(config: Arc<DevicesConfig>) -> Devices {
        Devices {
            lights: Lights::new(&config.lights),
            config,
        }
    }

    /// Returns the configuration of the devices.
    pub fn config(&self) -> &Arc<DevicesConfig> {
        &self.config
    }

    /// Runs the logic of all devices on the current inputs and outputs.
    pub fn update(&mut self, inputs: &ProcessDataView, outputs: &mut ProcessDataView) {
        self.lights.update(inputs, outputs);
    }

    /// Turns a light on or off. An unknown identifier has no effect.
    pub fn set_light(&self, id: &str, on: bool, outputs: &mut ProcessDataView) {
        self.lights.set(id, on, outputs);
    }

    /// Replaces the devices and turns off outputs that no device uses anymore.
    ///
    /// Other outputs keep their state. A button that is held during the change
    /// has no effect until it is pressed again.
    pub fn replace(
        &mut self,
        devices: Devices,
        inputs: &ProcessDataView,
        outputs: &mut ProcessDataView,
    ) {
        let previous = mem::replace(self, devices);
        for LightConfig { output, .. } in &previous.config.lights {
            if !self
                .config
                .lights
                .iter()
                .any(|light| light.output == *output)
            {
                outputs.set(*output, false);
            }
        }
        // New buttons start as pressed. Read them now to notice a press that
        // comes in the next cycle.
        self.update(inputs, outputs);
    }
}
