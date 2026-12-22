//! Topics and payloads of `kbus_mqtt_bridge`

use kbus::ProcessData;

use crate::kbus::Snapshot;

#[cfg(test)]
mod tests;

/// Reads the output number and the requested state from a message.
///
/// Returns `None` if the topic or the payload is invalid.
pub fn parse_command(prefix: &str, topic: &str, payload: &[u8]) -> Option<(usize, bool)> {
    let number = topic
        .strip_prefix(prefix)?
        .strip_prefix("/output/")?
        .parse()
        .ok()?;
    let value = match payload {
        b"true" | b"on" | b"ON" | b"\x01" => true,
        b"false" | b"off" | b"OFF" | b"\x00" => false,
        _ => return None,
    };
    Some((number, value))
}

/// Creates messages about changes of inputs during one connection.
pub struct InputMessages {
    prefix: String,
    /// Inputs in the previous snapshot, empty before the first one
    previous: ProcessData,
}

impl InputMessages {
    /// Starts with all inputs off, so the first snapshot reports active inputs.
    pub fn new(prefix: &str) -> InputMessages {
        InputMessages {
            prefix: prefix.to_owned(),
            previous: ProcessData::default(),
        }
    }

    /// Returns the topic and the payload for each changed input that no device
    /// uses.
    pub fn next(&mut self, snapshot: &Snapshot) -> Vec<(String, &'static str)> {
        let mut messages = Vec::new();
        for (number, value) in snapshot.inputs.iter().by_vals().enumerate() {
            let previous = self.previous.get(number).as_deref().copied();
            if value != previous.unwrap_or(false) && !snapshot.devices.uses_input(number) {
                messages.push((
                    format!("{}/input/{number}", self.prefix),
                    if value { "true" } else { "false" },
                ));
            }
        }
        self.previous.clone_from(&snapshot.inputs);
        messages
    }
}
