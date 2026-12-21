//! Devices

use kbus::ProcessDataView;

use self::lights::LightControls;
use crate::config::DevicesConfig;

mod button;
pub mod lights;

/// Local control of all devices.
#[derive(Debug)]
pub struct Devices {
    lights: LightControls,
}

impl Devices {
    /// Creates the devices from a checked configuration.
    pub fn new(config: &DevicesConfig) -> Devices {
        Devices {
            lights: LightControls::new(&config.lights),
        }
    }

    /// Runs the logic of all devices on the current inputs and outputs.
    pub fn update(&mut self, inputs: &ProcessDataView, outputs: &mut ProcessDataView) {
        self.lights.update(inputs, outputs);
    }
}
