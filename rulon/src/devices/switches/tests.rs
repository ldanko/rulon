use std::slice;

use kbus::bitvec::prelude::*;
use rstest::rstest;

use super::*;

const OFF: SwitchRequest = SwitchRequest::Off;
const ON: SwitchRequest = SwitchRequest::On {
    override_pause: false,
};
const OVERRIDE: SwitchRequest = SwitchRequest::On {
    override_pause: true,
};

/// Creates a switch with these times in minutes.
fn switch(output: usize, request_valid: Option<u32>, limit: Option<(u32, u32)>) -> SwitchConfig {
    SwitchConfig {
        id: output.to_string(),
        name: String::new(),
        area: None,
        enabled: true,
        output,
        request_valid_minutes: request_valid,
        max_on_minutes: limit.map(|(max_on, _)| max_on),
        pause_minutes: limit.map(|(_, pause)| pause),
        power_watts: None,
        power_multiplier: None,
        note: None,
    }
}

fn minutes(minutes: u64) -> Duration {
    Duration::from_secs(minutes * 60)
}

/// Sends requests to a switch on output 1 and moves the clock by a second at
/// a time for `length` minutes. A request has its minute and the state.
///
/// Returns the minutes when the output turned on, off, on again and so on.
#[track_caller]
fn changes(config: &SwitchConfig, requests: &[(u64, SwitchRequest)], length: u64) -> Vec<u64> {
    let mut switches = Switches::new(slice::from_ref(config));
    let mut outputs = bitbox![u8, Lsb0; 0; 8];
    let start = Instant::now();
    let mut changes = Vec::new();
    let mut previous = false;
    for second in 0..length * 60 {
        let now = start + Duration::from_secs(second);
        switches.update(now, &mut outputs);
        for (_, request) in requests.iter().filter(|(minute, _)| minute * 60 == second) {
            switches.set(&config.id, *request, now, &mut outputs);
        }
        if outputs[1] != previous {
            previous = outputs[1];
            assert_eq!(second % 60, 0, "a change between minutes");
            changes.push(second / 60);
        }
    }
    changes
}

#[rstest]
#[case::plain(None, None, &[(0, ON), (5, ON), (600, OFF)], &[0, 600])]
#[case::validity(Some(15), None, &[(0, ON)], &[0, 15])]
#[case::other_validity(Some(20), None, &[(0, ON)], &[0, 20])]
#[case::renewed(Some(15), None, &[(0, ON), (5, ON), (10, ON)], &[0, 25])]
#[case::turned_off_early(Some(15), None, &[(0, ON), (5, OFF)], &[0, 5])]
#[case::expired_request_returns(Some(15), None, &[(0, ON), (20, ON)], &[0, 15, 20, 35])]
#[case::limit(None, Some((30, 15)), &[(0, ON), (10, ON), (25, ON)], &[0, 30])]
#[case::on_during_pause(None, Some((30, 15)), &[(0, ON), (31, ON), (44, ON)], &[0, 30])]
#[case::on_after_pause(None, Some((30, 15)), &[(0, ON), (35, ON), (45, ON)], &[0, 30, 45, 75])]
#[case::off_during_pause(None, Some((30, 15)), &[(0, ON), (35, OFF), (36, ON)], &[0, 30])]
#[case::long_times(
    None,
    Some((23 * 60, 21 * 60)),
    &[(0, ON), (43 * 60, ON), (44 * 60, ON)],
    &[0, 23 * 60, 44 * 60, 67 * 60]
)]
#[case::override_pause(None, Some((30, 15)), &[(0, ON), (35, OVERRIDE)], &[0, 30, 35, 65])]
#[case::override_when_on(None, Some((30, 15)), &[(0, ON), (20, OVERRIDE)], &[0, 30])]
#[case::off_then_on(None, Some((30, 15)), &[(0, ON), (20, OFF), (21, ON)], &[0, 20, 21, 51])]
#[case::expiry_starts_no_pause(Some(15), Some((30, 15)), &[(0, ON), (16, ON)], &[0, 15, 16, 31])]
#[case::equal_times_start_the_pause(Some(15), Some((15, 15)), &[(0, ON), (16, ON)], &[0, 15])]
fn switch_turns_off_by_itself(
    #[case] request_valid: Option<u32>,
    #[case] limit: Option<(u32, u32)>,
    #[case] requests: &[(u64, SwitchRequest)],
    #[case] expected: &[u64],
) {
    let result = changes(&switch(1, request_valid, limit), requests, 72 * 60);

    assert_eq!(result, expected);
}

#[test]
fn thermostat_with_keep_alive_heats_in_cycles() {
    let requests: Vec<_> = (0..24).map(|index| (index * 5, ON)).collect();

    let result = changes(&switch(1, Some(15), Some((30, 15))), &requests, 120);

    assert_eq!(result, [0, 30, 45, 75, 90]);
}

#[test]
fn switches_are_independent() {
    let start = Instant::now();
    let mut outputs = bitbox![u8, Lsb0; 0; 8];
    let mut switches = Switches::new(&[switch(1, Some(15), None), switch(2, None, None)]);
    let outputs_on = |outputs: &ProcessDataView| outputs.iter_ones().collect::<Vec<_>>();

    switches.set("1", ON, start, &mut outputs);
    switches.set("2", ON, start, &mut outputs);
    let both = outputs_on(&outputs);
    switches.update(start + minutes(15), &mut outputs);
    let second = outputs_on(&outputs);
    switches.set("2", OFF, start + minutes(16), &mut outputs);

    assert_eq!(both, [1, 2]);
    assert_eq!(second, [2]);
    assert_eq!(outputs_on(&outputs), [0; 0]);
}

#[test]
fn state_tells_when_and_why_the_switch_turns_off() {
    let start = Instant::now();
    let start_time = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    let config = switch(1, Some(15), Some((30, 15)));
    let mut switches = Switches::new(slice::from_ref(&config));
    let mut outputs = bitbox![u8, Lsb0; 0; 8];
    // Moves the clock, repeats the request and reads the state.
    let mut state_at = |minute| {
        let now = start + minutes(minute);
        switches.update(now, &mut outputs);
        switches.set("1", ON, now, &mut outputs);
        let state = SwitchState::new(&config, &switches, now, start_time + minutes(minute));
        let minute = |seconds: u64| (seconds - 1_800_000_000) / 60;
        (
            state.turns_off.map(|off| (minute(off.at), off.reason)),
            state.paused_until.map(minute),
        )
    };

    let states = [0, 10, 20, 30, 40, 45].map(&mut state_at);

    assert_eq!(
        states,
        [
            (Some((15, TurnOffReason::RequestExpired)), None),
            (Some((25, TurnOffReason::RequestExpired)), None),
            (Some((30, TurnOffReason::Limit)), None),
            (None, Some(45)),
            (None, Some(45)),
            (Some((60, TurnOffReason::RequestExpired)), None),
        ]
    );
}

#[rstest]
#[case::shorter_limit(Some((10, 5)), false, Some(25))]
#[case::no_limit(None, true, None)]
fn new_times_apply_to_a_switch_that_is_on(
    #[case] limit: Option<(u32, u32)>,
    #[case] expected_on: bool,
    #[case] expected_pause: Option<u64>,
) {
    let start = Instant::now();
    let mut outputs = bitbox![u8, Lsb0; 0; 8];
    let mut previous = Switches::new(&[switch(1, None, Some((30, 15)))]);
    previous.set("1", ON, start, &mut outputs);

    let mut latest = Switches::new(&[switch(1, None, limit)]);
    latest.take_over(&previous, &mut outputs);
    latest.update(start + minutes(20), &mut outputs);

    assert_eq!(outputs[1], expected_on);
    let pause = latest.paused_until("1").map(|until| until - start);
    assert_eq!(pause, expected_pause.map(minutes));
}

#[test]
fn change_of_the_configuration_does_not_end_the_pause() {
    let start = Instant::now();
    let mut outputs = bitbox![u8, Lsb0; 0; 8];
    let config = switch(1, None, Some((30, 15)));
    let mut previous = Switches::new(slice::from_ref(&config));
    previous.set("1", ON, start, &mut outputs);
    previous.update(start + minutes(30), &mut outputs);

    let mut latest = Switches::new(&[config]);
    latest.take_over(&previous, &mut outputs);
    latest.set("1", ON, start + minutes(40), &mut outputs);

    assert!(!outputs[1]);
}
