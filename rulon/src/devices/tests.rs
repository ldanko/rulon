use std::time::Duration;

use kbus::bitvec::prelude::*;

use super::*;
use crate::config::{LightConfig, SwitchConfig};

fn devices(lights: &[(&str, usize, usize)]) -> Devices {
    let lights = lights
        .iter()
        .map(|&(id, output, input)| LightConfig {
            id: id.to_owned(),
            name: id.to_owned(),
            area: None,
            enabled: true,
            output,
            input: Some(input),
            max_outage_minutes: None,
            power_watts: None,
            power_multiplier: None,
            note: None,
        })
        .collect();
    Devices::new(Arc::new(DevicesConfig {
        lights,
        ..DevicesConfig::default()
    }))
}

#[test]
fn replacing_devices_turns_off_only_released_outputs() {
    let inputs = bitbox![u8, Lsb0; 0; 8];
    let mut outputs = bitbox![u8, Lsb0; 0; 8];
    let mut current = devices(&[("moved", 1, 1), ("deleted", 2, 2), ("renamed", 3, 3)]);
    for id in ["moved", "deleted", "renamed"] {
        current.set_light(id, true, &mut outputs);
    }

    let latest = devices(&[("moved", 4, 1), ("new_name", 3, 3)]);
    current.replace(latest, Instant::now(), &inputs, &mut outputs);

    assert_eq!(outputs.iter_ones().collect::<Vec<_>>(), [3]);
}

#[test]
fn disabled_light_is_off_and_keeps_its_channels() {
    let mut inputs = bitbox![u8, Lsb0; 0; 8];
    let mut outputs = bitbox![u8, Lsb0; 0; 8];
    let enabled = devices(&[("desk", 1, 1), ("hall", 2, 2)]);
    let mut config = DevicesConfig::clone(enabled.config());
    config.lights[0].enabled = false;
    let disabled = Devices::new(Arc::new(config));
    let mut current = enabled.clone();
    current.set_light("desk", true, &mut outputs);
    current.set_light("hall", true, &mut outputs);

    current.replace(disabled, Instant::now(), &inputs, &mut outputs);
    assert_eq!(outputs.iter_ones().collect::<Vec<_>>(), [2]);

    current.set_light("desk", true, &mut outputs);
    current.set_free_output(1, true, &mut outputs);
    inputs.set(1, true);
    current.update(Instant::now(), &inputs, &mut outputs);
    assert_eq!(outputs.iter_ones().collect::<Vec<_>>(), [2]);
    assert!(current.config().uses_input(1));

    // The button is still held.
    current.replace(enabled, Instant::now(), &inputs, &mut outputs);
    assert_eq!(outputs.iter_ones().collect::<Vec<_>>(), [2]);
    for pressed in [false, true] {
        inputs.set(1, pressed);
        current.update(Instant::now(), &inputs, &mut outputs);
    }
    assert_eq!(outputs.iter_ones().collect::<Vec<_>>(), [1, 2]);
}

#[test]
fn replacing_devices_neither_repeats_nor_loses_a_press() {
    let mut inputs = bitbox![u8, Lsb0; 0; 8];
    let mut outputs = bitbox![u8, Lsb0; 0; 8];
    let mut current = devices(&[("held", 1, 1), ("free", 2, 2)]);
    current.update(Instant::now(), &inputs, &mut outputs);
    inputs.set(1, true);
    current.update(Instant::now(), &inputs, &mut outputs);
    assert_eq!(outputs.iter_ones().collect::<Vec<_>>(), [1]);

    current.replace(current.clone(), Instant::now(), &inputs, &mut outputs);
    inputs.set(2, true);
    current.update(Instant::now(), &inputs, &mut outputs);

    assert_eq!(outputs.iter_ones().collect::<Vec<_>>(), [1, 2]);
}

/// Devices with one switch on output 3, whose requests are valid for an hour.
fn heating(id: &str) -> Devices {
    Devices::new(Arc::new(DevicesConfig {
        switches: vec![SwitchConfig {
            id: id.to_owned(),
            name: "Heating".to_owned(),
            area: None,
            enabled: true,
            output: 3,
            request_valid_minutes: Some(60),
            max_on_minutes: None,
            pause_minutes: None,
            power_watts: None,
            power_multiplier: None,
            note: None,
        }],
        ..DevicesConfig::default()
    }))
}

#[test]
fn change_of_devices_does_not_extend_the_time_of_a_switch() {
    const MINUTE: Duration = Duration::from_secs(60);
    let start = Instant::now();
    let inputs = bitbox![u8, Lsb0; 0; 8];
    let mut outputs = bitbox![u8, Lsb0; 0; 8];
    let mut current = heating("old_id");
    let turn_on = SwitchRequest::On {
        override_pause: false,
    };
    current.set_switch("old_id", turn_on, start, &mut outputs);

    let changed_at = start + 40 * MINUTE;
    current.replace(heating("new_id"), changed_at, &inputs, &mut outputs);
    let after_change = outputs[3];
    current.update(start + 59 * MINUTE, &inputs, &mut outputs);
    let before_expiry = outputs[3];
    current.update(start + 60 * MINUTE, &inputs, &mut outputs);

    assert!(after_change && before_expiry && !outputs[3]);
}

#[test]
fn new_switch_turns_its_output_off() {
    let inputs = bitbox![u8, Lsb0; 0; 8];
    let mut outputs = bitbox![u8, Lsb0; 0; 8];
    // Output 3 is free and a light uses output 4.
    let mut current = devices(&[("desk", 4, 1)]);
    current.set_free_output(3, true, &mut outputs);
    current.set_light("desk", true, &mut outputs);

    let mut config = DevicesConfig::clone(heating("heating").config());
    config.lights.clone_from(&current.config().lights);
    let latest = Devices::new(Arc::new(config));
    current.replace(latest, Instant::now(), &inputs, &mut outputs);

    assert_eq!(outputs.iter_ones().collect::<Vec<_>>(), [4]);
}
