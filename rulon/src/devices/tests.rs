use kbus::bitvec::prelude::*;

use super::*;

fn devices(lights: &[(&str, usize, usize)]) -> Devices {
    let lights = lights
        .iter()
        .map(|&(id, output, input)| LightConfig {
            id: id.to_owned(),
            name: id.to_owned(),
            area: None,
            output,
            input: Some(input),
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
