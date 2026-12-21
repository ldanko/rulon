//! Lights
//!
//! The requested output is the only state of a light.

use kbus::ProcessDataView;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{config::LightConfig, devices::button::Button};

#[cfg(test)]
mod tests;

/// A light and its current state.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct LightState {
    /// Stable identifier
    id: String,
    /// Name shown to the user
    name: String,
    /// Part of the house where the light is
    area: Option<String>,
    /// True when the light is on
    on: bool,
}

/// Reads the state of all lights from the requested outputs.
pub fn states(lights: &[LightConfig], outputs: &ProcessDataView) -> Vec<LightState> {
    lights
        .iter()
        .map(|light| LightState {
            id: light.id.clone(),
            name: light.name.clone(),
            area: light.area.clone(),
            on: outputs[light.output],
        })
        .collect()
}

/// A light toggled by a push button.
#[derive(Debug)]
struct LightControl {
    output: usize,
    button: Button,
}

/// Local control of all lights that have a push button.
#[derive(Debug)]
pub struct LightControls {
    controls: Vec<LightControl>,
}

impl LightControls {
    /// Creates the controls of the lights that have an input.
    pub fn new(lights: &[LightConfig]) -> LightControls {
        let controls = lights
            .iter()
            .filter_map(|light| {
                Some(LightControl {
                    output: light.output,
                    button: Button::new(light.input?),
                })
            })
            .collect();
        LightControls { controls }
    }

    /// Toggles each light whose button has been pressed since the last call.
    pub fn update(&mut self, inputs: &ProcessDataView, outputs: &mut ProcessDataView) {
        for LightControl { output, button } in &mut self.controls {
            if button.update(inputs) {
                let on = outputs[*output];
                outputs.set(*output, !on);
            }
        }
    }
}
