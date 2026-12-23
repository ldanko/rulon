use kbus::bitvec::prelude::*;

use super::*;

fn light(output: usize, input: Option<usize>) -> LightConfig {
    LightConfig {
        id: output.to_string(),
        name: String::new(),
        area: None,
        enabled: true,
        output,
        input,
        max_outage_minutes: None,
        power_watts: None,
        power_multiplier: None,
        note: None,
    }
}

#[test]
fn press_toggles_every_light_with_this_input() {
    // The light on output 3 has no button.
    let lights = [light(2, Some(1)), light(5, Some(1)), light(3, None)];
    let mut lights = Lights::new(&lights);
    let mut inputs = bitbox![u8, Lsb0; 0; 8];
    let mut outputs = bitbox![u8, Lsb0; 0; 8];
    // The light on output 5 is already on.
    outputs.set(5, true);

    let outputs_on: Vec<Vec<usize>> = [false, true, false, true]
        .into_iter()
        .map(|pressed| {
            inputs.set(1, pressed);
            lights.update(&inputs, &mut outputs);
            outputs.iter_ones().collect()
        })
        .collect();

    assert_eq!(outputs_on, [vec![5], vec![2], vec![2], vec![5]]);
}
