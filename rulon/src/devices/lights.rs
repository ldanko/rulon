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
    #[serde(flatten)]
    config: LightConfig,
    /// True when the light is on
    on: bool,
}

/// Reads the state of all lights from the requested outputs.
pub fn states(lights: &[LightConfig], outputs: &ProcessDataView) -> Vec<LightState> {
    lights
        .iter()
        .map(|light| LightState {
            config: light.clone(),
            on: outputs[light.output],
        })
        .collect()
}

/// A light controlled by one output.
#[derive(Debug, Clone, PartialEq)]
struct Light {
    id: String,
    output: usize,
    button: Option<Button>,
}

/// Local control of all enabled lights.
#[derive(Debug, Clone, PartialEq)]
pub struct Lights {
    lights: Vec<Light>,
}

impl Lights {
    /// Creates the lights from a checked configuration.
    pub fn new(lights: &[LightConfig]) -> Lights {
        let lights = lights
            .iter()
            .filter(|light| light.enabled)
            .map(|light| Light {
                id: light.id.clone(),
                output: light.output,
                button: light.input.map(Button::new),
            })
            .collect();
        Lights { lights }
    }

    /// Toggles each light whose button has been pressed since the last call.
    pub fn update(&mut self, inputs: &ProcessDataView, outputs: &mut ProcessDataView) {
        for Light { output, button, .. } in &mut self.lights {
            if let Some(button) = button
                && button.update(inputs)
            {
                let on = outputs[*output];
                outputs.set(*output, !on);
            }
        }
    }

    /// Turns a light on or off. The identifier of an unknown or disabled light
    /// has no effect.
    pub fn set(&self, id: &str, on: bool, outputs: &mut ProcessDataView) {
        if let Some(light) = self.lights.iter().find(|light| light.id == id) {
            outputs.set(light.output, on);
        }
    }
}
