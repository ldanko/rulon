use std::time::Duration;

use kbus::bitvec::prelude::*;
use rstest::rstest;

use super::*;
use crate::config::{CoverConfig, LightConfig, SwitchConfig};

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

/// Creates a cover on outputs 1 and 2 that moves for 3 seconds at most, with
/// buttons on inputs 1 and 2.
fn blind() -> CoverConfig {
    CoverConfig {
        id: "blind".to_owned(),
        name: "Blind".to_owned(),
        area: None,
        enabled: true,
        output_open: 1,
        output_close: 2,
        travel_open_seconds: 1.0,
        travel_close_seconds: 1.0,
        travel_margin_seconds: 2.0,
        tilt_open_seconds: None,
        tilt_close_seconds: None,
        input_open: Some(1),
        input_close: Some(2),
        hold_ms: Some(500),
        direction_pause_ms: 600,
        note: None,
    }
}

fn with_covers(covers: Vec<CoverConfig>) -> Devices {
    Devices::new(Arc::new(DevicesConfig {
        covers,
        ..DevicesConfig::default()
    }))
}

#[rstest]
#[case::same_configuration(|_: &mut DevicesConfig| {}, true)]
#[case::other_device(|config: &mut DevicesConfig| config.lights = light_on(5), true)]
#[case::name(|config: &mut DevicesConfig| config.covers[0].name.push('2'), false)]
#[case::disabled(|config: &mut DevicesConfig| config.covers[0].enabled = false, false)]
#[case::deleted(|config: &mut DevicesConfig| config.covers.clear(), false)]
#[case::output_taken_by_a_light(
    |config: &mut DevicesConfig| {
        config.covers[0].output_open = 3;
        config.lights = light_on(1);
    },
    false
)]
fn only_a_change_of_a_moving_cover_stops_it(
    #[case] change: fn(&mut DevicesConfig),
    #[case] expected: bool,
) {
    let start = Instant::now();
    let inputs = bitbox![u8, Lsb0; 0; 8];
    let mut outputs = bitbox![u8, Lsb0; 0; 8];
    let mut current = with_covers(vec![blind()]);
    current.update(start, &inputs, &mut outputs);
    let opened_at = start + Duration::from_secs(1);
    current.control_cover("blind", CoverAction::Open, opened_at, &mut outputs);
    assert_eq!(outputs.iter_ones().collect::<Vec<_>>(), [1]);

    let mut config = DevicesConfig::clone(current.config());
    change(&mut config);
    let changed_at = opened_at + Duration::from_secs(1);
    let latest = Devices::new(Arc::new(config));
    current.replace(latest, changed_at, &inputs, &mut outputs);

    assert_eq!(outputs[1], expected);
    assert_eq!(outputs.count_ones(), usize::from(expected));
}

#[test]
fn change_of_another_device_keeps_a_waiting_movement() {
    let start = Instant::now();
    let at = |millis| start + Duration::from_millis(millis);
    let inputs = bitbox![u8, Lsb0; 0; 8];
    let mut outputs = bitbox![u8, Lsb0; 0; 8];
    let mut current = with_covers(vec![blind()]);
    current.update(start, &inputs, &mut outputs);
    current.control_cover("blind", CoverAction::Open, at(1000), &mut outputs);
    current.control_cover("blind", CoverAction::Close, at(1500), &mut outputs);

    let mut config = DevicesConfig::clone(current.config());
    config.lights = light_on(5);
    let latest = Devices::new(Arc::new(config));
    current.replace(latest, at(1800), &inputs, &mut outputs);
    current.update(at(2099), &inputs, &mut outputs);
    assert_eq!(outputs.count_ones(), 0);

    current.update(at(2100), &inputs, &mut outputs);
    assert_eq!(outputs.iter_ones().collect::<Vec<_>>(), [2]);
}

/// Returns the configuration of a light on this output.
fn light_on(output: usize) -> Vec<LightConfig> {
    devices(&[("desk", output, 1)]).config().lights.clone()
}

#[rstest]
#[case::other_device(|config: &mut DevicesConfig| config.lights = light_on(5), true)]
#[case::same_cover(|config: &mut DevicesConfig| config.covers[0].name.push('2'), false)]
fn button_held_during_a_change_never_starts_a_cover(
    #[case] change: fn(&mut DevicesConfig),
    #[case] keeps_moving: bool,
) {
    let start = Instant::now();
    let at = |millis| start + Duration::from_millis(millis);
    let mut inputs = bitbox![u8, Lsb0; 0; 8];
    let mut outputs = bitbox![u8, Lsb0; 0; 8];
    let mut current = with_covers(vec![blind()]);
    current.update(start, &inputs, &mut outputs);
    inputs.set(1, true);
    current.update(at(1000), &inputs, &mut outputs);

    let mut config = DevicesConfig::clone(current.config());
    change(&mut config);
    let latest = Devices::new(Arc::new(config));
    current.replace(latest, at(1100), &inputs, &mut outputs);
    current.update(at(2500), &inputs, &mut outputs);
    assert_eq!(outputs[1], keeps_moving);

    // The cover that still moves knows that this is the end of a hold.
    inputs.set(1, false);
    current.update(at(2600), &inputs, &mut outputs);
    assert_eq!(outputs.count_ones(), 0);
}

/// Sends random requests, presses and changes of the configuration to a cover
/// for 40 minutes of its time, and checks its two outputs in each cycle.
#[test]
fn random_requests_never_break_the_rules_of_the_drive() {
    const CYCLE: Duration = Duration::from_millis(10);
    // Times in cycles
    const PAUSE: u32 = 60;
    const LONGEST_MOVE: u32 = 300;

    let mut seed = 0x2545_f491_u32;
    // Xorshift, which always gives the same sequence.
    let mut random = |end: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed % end
    };
    let mut renamed = blind();
    renamed.name = "Renamed".to_owned();
    let mut swapped = blind();
    (swapped.output_open, swapped.output_close) = (2, 1);
    let mut disabled = blind();
    disabled.enabled = false;
    let configs = [
        vec![blind()],
        vec![renamed],
        vec![swapped],
        vec![disabled],
        vec![],
    ];

    let mut inputs = bitbox![u8, Lsb0; 0; 8];
    let mut outputs = bitbox![u8, Lsb0; 0; 8];
    let mut current = with_covers(vec![blind()]);
    let start = Instant::now();
    // The last cycle with each output on, and the start of its movement
    let mut last_on = [None, None];
    let mut started = [0; 2];
    let mut changes_of_direction = 0;
    let mut whole_moves = 0;
    let mut both_pressed = 0;
    for cycle in 1..=240_000 {
        let now = start + cycle * CYCLE;
        for input in [1, 2] {
            // Presses are shorter than the time between them.
            if random(if inputs[input] { 60 } else { 600 }) == 0 {
                let pressed = inputs[input];
                inputs.set(input, !pressed);
            }
        }
        current.update(now, &inputs, &mut outputs);
        match random(400) {
            0..=2 => current.control_cover("blind", CoverAction::Open, now, &mut outputs),
            3..=5 => current.control_cover("blind", CoverAction::Close, now, &mut outputs),
            6 => current.control_cover("blind", CoverAction::Stop, now, &mut outputs),
            7 if random(4) == 0 => {
                let config = configs[random(5) as usize].clone();
                current.replace(with_covers(config), now, &inputs, &mut outputs);
            }
            _ => {}
        }

        assert!(!(outputs[1] && outputs[2]), "both directions are on");
        if inputs[1] && inputs[2] {
            both_pressed += 1;
            assert_eq!(outputs.count_ones(), 0, "both buttons are pressed");
        }
        for index in 0..2 {
            if !outputs[index + 1] {
                continue;
            }
            if last_on[index] != Some(cycle - 1) {
                started[index] = cycle;
                if let Some(other) = last_on[1 - index] {
                    // The other output turned off one cycle after this time.
                    assert!(cycle - other > PAUSE, "too short pause");
                    changes_of_direction += usize::from(last_on[index] < Some(other));
                }
            }
            last_on[index] = Some(cycle);
            let moving = cycle - started[index];
            assert!(moving < LONGEST_MOVE, "too long movement");
            whole_moves += usize::from(moving == LONGEST_MOVE - 1);
        }
    }

    // The sequence has reached what the test is about.
    assert!(changes_of_direction > 100, "{changes_of_direction}");
    assert!(whole_moves > 10, "{whole_moves}");
    assert!(both_pressed > 100, "{both_pressed}");
}
