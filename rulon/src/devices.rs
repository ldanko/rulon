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

    /// Turns a light on or off. The identifier of an unknown or disabled light
    /// has no effect.
    pub fn set_light(&self, id: &str, on: bool, outputs: &mut ProcessDataView) {
        self.lights.set(id, on, outputs);
    }

    /// Sets an output that no device uses. Another output does not change.
    pub fn set_free_output(&self, number: usize, value: bool, outputs: &mut ProcessDataView) {
        if !self.config.uses_output(number)
            && let Some(mut output) = outputs.get_mut(number)
        {
            output.set(value);
        }
    }

    /// Turns off all outputs that no device uses.
    pub fn turn_off_free_outputs(&self, outputs: &mut ProcessDataView) {
        for number in 0..outputs.len() {
            self.set_free_output(number, false, outputs);
        }
    }

    /// Replaces the devices. Turns off outputs that no device uses anymore and
    /// outputs of disabled devices.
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
            self.set_free_output(*output, false, outputs);
        }
        for light in self.config.lights.iter().filter(|light| !light.enabled) {
            outputs.set(light.output, false);
        }
        // New buttons start as pressed. Read them now to notice a press that
        // comes in the next cycle.
        self.update(inputs, outputs);
    }
}
