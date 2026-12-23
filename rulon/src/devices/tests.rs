use kbus::bitvec::prelude::*;

use super::*;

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
    Devices::new(Arc::new(DevicesConfig { lights }))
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
    current.replace(latest, &inputs, &mut outputs);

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

    current.replace(disabled, &inputs, &mut outputs);
    assert_eq!(outputs.iter_ones().collect::<Vec<_>>(), [2]);

    current.set_light("desk", true, &mut outputs);
    current.set_free_output(1, true, &mut outputs);
    inputs.set(1, true);
    current.update(&inputs, &mut outputs);
    assert_eq!(outputs.iter_ones().collect::<Vec<_>>(), [2]);
    assert!(current.config().uses_input(1));

    // The button is still held.
    current.replace(enabled, &inputs, &mut outputs);
    assert_eq!(outputs.iter_ones().collect::<Vec<_>>(), [2]);
    for pressed in [false, true] {
        inputs.set(1, pressed);
        current.update(&inputs, &mut outputs);
    }
    assert_eq!(outputs.iter_ones().collect::<Vec<_>>(), [1, 2]);
}

#[test]
fn replacing_devices_neither_repeats_nor_loses_a_press() {
    let mut inputs = bitbox![u8, Lsb0; 0; 8];
    let mut outputs = bitbox![u8, Lsb0; 0; 8];
    let mut current = devices(&[("held", 1, 1), ("free", 2, 2)]);
    current.update(&inputs, &mut outputs);
    inputs.set(1, true);
    current.update(&inputs, &mut outputs);
    assert_eq!(outputs.iter_ones().collect::<Vec<_>>(), [1]);

    current.replace(current.clone(), &inputs, &mut outputs);
    inputs.set(2, true);
    current.update(&inputs, &mut outputs);

    assert_eq!(outputs.iter_ones().collect::<Vec<_>>(), [1, 2]);
}
