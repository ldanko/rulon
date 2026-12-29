//! Devices

use std::{mem, sync::Arc, time::Instant};

use kbus::ProcessDataView;

use self::{
    covers::{CoverAction, Covers},
    lights::Lights,
    switches::{SwitchRequest, Switches},
};
use crate::config::DevicesConfig;

mod button;
pub mod covers;
pub mod lights;
pub mod switches;
#[cfg(test)]
mod tests;

/// Local control of all devices.
#[derive(Debug, Clone, PartialEq)]
pub struct Devices {
    config: Arc<DevicesConfig>,
    lights: Lights,
    switches: Switches,
    covers: Covers,
}

impl Devices {
    /// Creates the devices from a checked configuration.
    pub fn new(config: Arc<DevicesConfig>) -> Devices {
        Devices {
            lights: Lights::new(&config.lights),
            switches: Switches::new(&config.switches),
            covers: Covers::new(&config.covers),
            config,
        }
    }

    /// Returns the configuration of the devices.
    pub fn config(&self) -> &Arc<DevicesConfig> {
        &self.config
    }

    /// Returns the switches with their state.
    pub fn switches(&self) -> &Switches {
        &self.switches
    }

    /// Returns the covers with their state.
    pub fn covers(&self) -> &Covers {
        &self.covers
    }

    /// Runs the logic of all devices on the current inputs and outputs.
    pub fn update(
        &mut self,
        now: Instant,
        inputs: &ProcessDataView,
        outputs: &mut ProcessDataView,
    ) {
        self.lights.update(inputs, outputs);
        self.switches.update(now, outputs);
        self.covers.update(now, inputs, outputs);
    }

    /// Turns a light on or off. The identifier of an unknown or disabled light
    /// has no effect.
    pub fn set_light(&self, id: &str, on: bool, outputs: &mut ProcessDataView) {
        self.lights.set(id, on, outputs);
    }

    /// Turns a switch on or off. The identifier of an unknown or disabled switch
    /// has no effect.
    pub fn set_switch(
        &mut self,
        id: &str,
        request: SwitchRequest,
        now: Instant,
        outputs: &mut ProcessDataView,
    ) {
        self.switches.set(id, request, now, outputs);
    }

    /// Opens, closes or stops a cover. The identifier of an unknown or disabled
    /// cover has no effect, and neither has a request to move a cover that is
    /// locked by its buttons.
    pub fn control_cover(
        &mut self,
        id: &str,
        action: CoverAction,
        now: Instant,
        outputs: &mut ProcessDataView,
    ) {
        self.covers.control(id, action, now, outputs);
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
    /// Other outputs keep their state, except that a switch starts turned off on
    /// an output that had no switch before, and a cover stops unless its
    /// configuration is the same. A button that is held during the change has no
    /// effect until it is pressed again, except on such an unchanged cover.
    pub fn replace(
        &mut self,
        devices: Devices,
        now: Instant,
        inputs: &ProcessDataView,
        outputs: &mut ProcessDataView,
    ) {
        let previous = mem::replace(self, devices);
        let used = previous.config.devices();
        for output in used.flat_map(|device| device.outputs.numbers()) {
            self.set_free_output(output, false, outputs);
        }
        let disabled = self.config.devices().filter(|device| !device.enabled);
        for output in disabled.flat_map(|device| device.outputs.numbers()) {
            outputs.set(output, false);
        }
        self.covers.take_over(&previous.covers, outputs);
        self.switches.take_over(&previous.switches, outputs);
        // New buttons start as pressed. Read them now to notice a press that
        // comes in the next cycle.
        self.update(now, inputs, outputs);
    }
}
