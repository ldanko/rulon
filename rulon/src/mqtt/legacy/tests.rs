use std::sync::Arc;

use kbus::bitvec::prelude::*;
use rstest::rstest;

use super::*;
use crate::{
    config::{DevicesConfig, LightConfig},
    devices::{covers::Covers, switches::Switches},
};

const PREFIX: &str = "pfc200/00:30:de:48:18:71";

#[rstest]
#[case::true_text("/output/50", b"true", Some((50, true)))]
#[case::on("/output/50", b"on", Some((50, true)))]
#[case::uppercase_on("/output/50", b"ON", Some((50, true)))]
#[case::byte_one("/output/50", b"\x01", Some((50, true)))]
#[case::false_text("/output/0", b"false", Some((0, false)))]
#[case::off("/output/0", b"off", Some((0, false)))]
#[case::uppercase_off("/output/0", b"OFF", Some((0, false)))]
#[case::byte_zero("/output/0", b"\x00", Some((0, false)))]
#[case::digit("/output/50", b"1", None)]
#[case::other_case("/output/50", b"True", None)]
#[case::empty("/output/50", b"", None)]
#[case::input("/input/50", b"true", None)]
#[case::not_a_number("/output/all", b"true", None)]
#[case::longer_prefix("0/output/50", b"true", None)]
fn command_has_a_known_topic_and_payload(
    #[case] topic: &str,
    #[case] payload: &[u8],
    #[case] expected: Option<(usize, bool)>,
) {
    let result = parse_command(PREFIX, &format!("{PREFIX}{topic}"), payload);

    assert_eq!(result, expected);
}

/// Creates a state of three inputs, some of them used by lights.
fn snapshot(inputs: [bool; 3], used_inputs: &[usize]) -> Snapshot {
    let light = |&input| LightConfig {
        id: format!("light_{input}"),
        name: "Light".to_owned(),
        area: None,
        enabled: true,
        output: input,
        input: Some(input),
        max_outage_minutes: None,
        power_watts: None,
        power_multiplier: None,
        note: None,
    };
    Snapshot {
        inputs: inputs.iter().collect(),
        outputs: bitbox![u8, Lsb0; 0; 3],
        devices: Arc::new(DevicesConfig {
            lights: used_inputs.iter().map(light).collect(),
            ..DevicesConfig::default()
        }),
        switches: Switches::default(),
        covers: Covers::default(),
    }
}

fn message(input: usize, payload: &'static str) -> (String, &'static str) {
    (format!("pfc200/00:30:de:48:18:71/input/{input}"), payload)
}

#[test]
fn active_inputs_and_then_both_edges_are_published_once() {
    let mut messages = InputMessages::new(PREFIX);

    let active = messages.next(&snapshot([false, true, true], &[]));
    let unchanged = messages.next(&snapshot([false, true, true], &[]));
    let changed = messages.next(&snapshot([true, false, true], &[]));

    assert_eq!(active, [message(1, "true"), message(2, "true")]);
    assert_eq!(unchanged, []);
    assert_eq!(changed, [message(0, "true"), message(1, "false")]);
}

#[test]
fn input_is_not_published_while_a_device_uses_it() {
    let mut messages = InputMessages::new(PREFIX);

    let active = messages.next(&snapshot([true, false, false], &[0, 1]));
    let pressed = messages.next(&snapshot([false, true, true], &[0, 1]));
    let released = messages.next(&snapshot([false, false, true], &[0, 1]));

    assert_eq!(active, []);
    assert_eq!(pressed, [message(2, "true")]);
    assert_eq!(released, []);
}
