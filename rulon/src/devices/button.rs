//! Momentary push buttons
//!
//! A button only interprets its input. The device that owns the button decides
//! what a press does. Devices that share an input have their own buttons, which
//! always give the same result.

use kbus::ProcessDataView;

#[cfg(test)]
mod tests;

/// A momentary push button connected to an input.
#[derive(Debug, Clone, PartialEq)]
pub struct Button {
    input: usize,
    /// State at the last update. Starts as pressed, so that a button held
    /// during startup has no effect.
    pressed: bool,
}

impl Button {
    /// Creates a button connected to an existing input.
    pub fn new(input: usize) -> Button {
        Button {
            input,
            pressed: true,
        }
    }

    /// Reads the input and returns true if the button has been pressed since
    /// the last call. Holding and releasing it returns false.
    pub fn update(&mut self, inputs: &ProcessDataView) -> bool {
        let was_pressed = self.pressed;
        self.pressed = inputs[self.input];
        self.pressed && !was_pressed
    }

    /// Returns true if the button was pressed at the last update.
    pub fn is_pressed(&self) -> bool {
        self.pressed
    }
}
