use std::slice;

use kbus::bitvec::prelude::*;
use rstest::rstest;

use self::{Direction::*, Step::*};
use super::*;

/// States of the opening and the closing output
const OPENING: [bool; 2] = [true, false];
const CLOSING: [bool; 2] = [false, true];
const OFF: [bool; 2] = [false, false];

/// Something that happens to a cover in a test.
#[derive(Debug, Clone, Copy)]
enum Step {
    /// The button of this direction is pressed.
    Press(Direction),
    /// The button of this direction is released.
    Release(Direction),
    /// A request to move comes from the panel, API, MCP or Home Assistant.
    Request(Direction),
    /// A request to stop comes from there.
    Stop,
}

/// Creates a cover that opens in 30 s and closes in 10 s, with a margin of 2 s.
fn cover(direction_pause_ms: u32) -> CoverConfig {
    CoverConfig {
        id: "blind".to_owned(),
        name: "Blind".to_owned(),
        area: None,
        enabled: true,
        output_open: 1,
        output_close: 2,
        travel_open_seconds: 30.0,
        travel_close_seconds: 10.0,
        travel_margin_seconds: 2.0,
        tilt_open_seconds: None,
        tilt_close_seconds: None,
        input_open: Some(3),
        input_close: Some(4),
        hold_ms: Some(500),
        direction_pause_ms,
        note: None,
    }
}

/// Moves the clock by 10 ms at a time for a minute and executes the steps. A step
/// has its time in milliseconds.
///
/// Returns the times of all changes of the outputs and the states after them.
fn changes(config: &CoverConfig, steps: &[(u64, Step)]) -> Vec<(u64, [bool; 2])> {
    let mut covers = Covers::new(slice::from_ref(config));
    let mut inputs = bitbox![u8, Lsb0; 0; 8];
    let mut outputs = bitbox![u8, Lsb0; 0; 8];
    let start = Instant::now();
    let mut changes = Vec::new();
    let mut previous = OFF;
    for millis in (0..60_000).step_by(10) {
        let now = start + Duration::from_millis(millis);
        let steps = steps.iter().filter(|(time, _)| *time == millis);
        for (_, step) in steps.clone() {
            match step {
                Press(Open) => inputs.set(3, true),
                Press(Close) => inputs.set(4, true),
                Release(Open) => inputs.set(3, false),
                Release(Close) => inputs.set(4, false),
                Request(_) | Stop => {}
            }
        }
        covers.update(now, &inputs, &mut outputs);
        for (_, step) in steps {
            let action = match step {
                Request(Open) => CoverAction::Open,
                Request(Close) => CoverAction::Close,
                Stop => CoverAction::Stop,
                Press(_) | Release(_) => continue,
            };
            covers.control(&config.id, action, now, &mut outputs);
        }
        let current = [outputs[1], outputs[2]];
        if current != previous {
            changes.push((millis, current));
            previous = current;
        }
    }
    changes
}

#[rstest]
#[case::whole_way_open(
    &[(1000, Request(Open))],
    &[(1000, OPENING), (33_000, OFF)]
)]
#[case::whole_way_closed(
    &[(1000, Request(Close))],
    &[(1000, CLOSING), (13_000, OFF)]
)]
#[case::repeated_request_does_not_extend(
    &[(1000, Request(Close)), (9000, Request(Close))],
    &[(1000, CLOSING), (13_000, OFF)]
)]
#[case::stop(
    &[(1000, Request(Open)), (3000, Stop)],
    &[(1000, OPENING), (3000, OFF)]
)]
#[case::stop_at_rest(&[(1000, Stop)], &[])]
#[case::other_direction(
    &[(1000, Request(Open)), (3000, Request(Close))],
    &[(1000, OPENING), (3000, OFF), (3600, CLOSING), (15_600, OFF)]
)]
#[case::other_direction_after_a_stop(
    &[(1000, Request(Open)), (3000, Stop), (3400, Request(Close))],
    &[(1000, OPENING), (3000, OFF), (3600, CLOSING), (15_600, OFF)]
)]
#[case::other_direction_long_after_a_stop(
    &[(1000, Request(Open)), (3000, Stop), (5000, Request(Close))],
    &[(1000, OPENING), (3000, OFF), (5000, CLOSING), (17_000, OFF)]
)]
#[case::same_direction_after_a_stop(
    &[(1000, Request(Close)), (3000, Stop), (3100, Request(Close))],
    &[(1000, CLOSING), (3000, OFF), (3100, CLOSING), (15_100, OFF)]
)]
#[case::stop_during_the_pause(
    &[(1000, Request(Open)), (3000, Request(Close)), (3300, Stop)],
    &[(1000, OPENING), (3000, OFF)]
)]
#[case::first_request_waits_for_the_pause(
    &[(0, Request(Close))],
    &[(600, CLOSING), (12_600, OFF)]
)]
fn cover_moves_on_request(#[case] steps: &[(u64, Step)], #[case] expected: &[(u64, [bool; 2])]) {
    assert_eq!(changes(&cover(600), steps), expected);
}

#[test]
fn extreme_times_do_not_stop_the_loop() {
    let mut config = cover(u32::MAX);
    config.travel_open_seconds = 1e19;
    config.travel_margin_seconds = 1e19;
    let requests = [(1000, Request(Open)), (2000, Request(Close))];

    // The first movement waits for the pause of 49 days.
    assert_eq!(changes(&config, &requests), []);

    config.direction_pause_ms = 600;
    let result = changes(&config, &requests[..1]);
    assert_eq!(result, [(1000, OPENING)]);
}

#[test]
fn pause_has_the_configured_length() {
    let requests = [(1000, Request(Close)), (2000, Request(Open))];

    let result = changes(&cover(1500), &requests);

    assert_eq!(result[1..3], [(2000, OFF), (3500, OPENING)]);
}

/// Each case describes the button that opens. The test runs it also with both
/// directions swapped. The whole way takes 12 s with the margin.
#[rstest]
#[case::click(&[(1000, Press(Open)), (1200, Release(Open))], &[(1000, OPENING), (13_000, OFF)])]
#[case::longest_click(
    &[(1000, Press(Open)), (1490, Release(Open))],
    &[(1000, OPENING), (13_000, OFF)]
)]
#[case::shortest_hold(
    &[(1000, Press(Open)), (1500, Release(Open))],
    &[(1000, OPENING), (1500, OFF)]
)]
#[case::hold(&[(1000, Press(Open)), (5000, Release(Open))], &[(1000, OPENING), (5000, OFF)])]
#[case::hold_after_the_end(
    &[(1000, Press(Open)), (20_000, Release(Open))],
    &[(1000, OPENING), (13_000, OFF)]
)]
#[case::stop_with_the_same_button(
    &[(1000, Press(Open)), (1100, Release(Open)), (3000, Press(Open)), (8000, Release(Open))],
    &[(1000, OPENING), (3000, OFF)]
)]
#[case::stop_with_the_other_button(
    &[(1000, Press(Open)), (1100, Release(Open)), (3000, Press(Close)), (8000, Release(Close))],
    &[(1000, OPENING), (3000, OFF)]
)]
#[case::stop_just_after_the_start(
    &[(1000, Press(Open)), (1010, Release(Open)), (1020, Press(Open)), (1030, Release(Open))],
    &[(1000, OPENING), (1020, OFF)]
)]
#[case::press_exactly_at_the_end(
    &[(1000, Press(Open)), (1100, Release(Open)), (13_000, Press(Open)), (13_100, Release(Open))],
    &[(1000, OPENING), (13_000, OFF)]
)]
#[case::stop_after_a_request(
    &[(1000, Request(Open)), (2000, Press(Open)), (5000, Release(Open))],
    &[(1000, OPENING), (2000, OFF)]
)]
#[case::stop_after_a_request_with_the_other_button(
    &[(1000, Request(Open)), (2000, Press(Close)), (2100, Release(Close))],
    &[(1000, OPENING), (2000, OFF)]
)]
#[case::new_press_after_a_stop(
    &[
        (1000, Press(Open)), (1100, Release(Open)), (3000, Press(Open)), (3100, Release(Open)),
        (4000, Press(Open)), (4100, Release(Open)),
    ],
    &[(1000, OPENING), (3000, OFF), (4000, OPENING), (16_000, OFF)]
)]
#[case::other_direction_waits_for_the_pause(
    &[
        (1000, Press(Open)), (1100, Release(Open)), (3000, Press(Close)), (3100, Release(Close)),
        (3200, Press(Close)), (3300, Release(Close)),
    ],
    &[(1000, OPENING), (3000, OFF), (3600, CLOSING), (15_600, OFF)]
)]
#[case::hold_released_during_the_pause(
    &[
        (1000, Request(Open)), (3000, Stop),
        (3010, Press(Close)), (3550, Release(Close)),
    ],
    &[(1000, OPENING), (3000, OFF)]
)]
#[case::press_cancels_a_waiting_movement(
    &[
        (1000, Request(Open)), (3000, Request(Close)),
        (3200, Press(Close)), (3300, Release(Close)),
    ],
    &[(1000, OPENING), (3000, OFF)]
)]
#[case::both_at_once(
    &[
        (1000, Press(Open)), (1000, Press(Close)), (2000, Release(Open)), (3000, Release(Close)),
    ],
    &[]
)]
#[case::second_joins_and_first_is_released(
    &[
        (1000, Press(Open)), (2000, Press(Close)), (3000, Release(Open)), (4000, Release(Close)),
    ],
    &[(1000, OPENING), (2000, OFF)]
)]
#[case::second_joins_and_is_released(
    &[
        (1000, Press(Open)), (2000, Press(Close)), (3000, Release(Close)), (4000, Release(Open)),
    ],
    &[(1000, OPENING), (2000, OFF)]
)]
#[case::pressed_again_before_both_are_released(
    &[
        (1000, Press(Open)), (1000, Press(Close)), (2000, Release(Open)), (2100, Press(Open)),
        (3000, Release(Close)), (4000, Release(Open)),
    ],
    &[]
)]
#[case::new_press_after_both(
    &[
        (1000, Press(Open)), (1000, Press(Close)), (2000, Release(Open)), (2000, Release(Close)),
        (3000, Press(Open)), (3100, Release(Open)),
    ],
    &[(3000, OPENING), (15_000, OFF)]
)]
#[case::request_while_both_block(
    &[
        (1000, Press(Open)), (1000, Press(Close)), (2000, Request(Open)),
        (3000, Release(Open)), (3500, Request(Open)), (4000, Release(Close)),
        (5000, Request(Open)),
    ],
    &[(5000, OPENING), (17_000, OFF)]
)]
#[case::request_takes_over_a_hold(
    &[(1000, Press(Open)), (2000, Request(Open)), (3000, Release(Open))],
    &[(1000, OPENING), (13_000, OFF)]
)]
#[case::other_request_takes_over_a_hold(
    &[(1000, Press(Open)), (2000, Request(Close)), (3000, Release(Open))],
    &[(1000, OPENING), (2000, OFF), (2600, CLOSING), (14_600, OFF)]
)]
#[case::requested_stop_during_a_hold(
    &[(1000, Press(Open)), (2000, Stop), (3000, Release(Open))],
    &[(1000, OPENING), (2000, OFF)]
)]
#[case::held_since_the_start(
    &[(0, Press(Open)), (2000, Release(Open)), (3000, Press(Open)), (3100, Release(Open))],
    &[(3000, OPENING), (15_000, OFF)]
)]
fn buttons_move_and_stop_the_cover(
    #[case] steps: &[(u64, Step)],
    #[case] expected: &[(u64, [bool; 2])],
    #[values(false, true)] swapped: bool,
) {
    let mut config = cover(600);
    config.travel_open_seconds = 10.0;
    let swap = |direction| match direction {
        Open => Close,
        Close => Open,
    };
    let mut steps = steps.to_vec();
    let mut expected = expected.to_vec();
    if swapped {
        for (_, step) in &mut steps {
            *step = match *step {
                Press(direction) => Press(swap(direction)),
                Release(direction) => Release(swap(direction)),
                Request(direction) => Request(swap(direction)),
                Stop => Stop,
            };
        }
        for (_, outputs) in &mut expected {
            outputs.reverse();
        }
    }

    assert_eq!(changes(&config, &steps), expected);
}

#[test]
fn without_a_hold_time_every_release_stops() {
    let mut config = cover(600);
    config.hold_ms = Some(0);

    let result = changes(&config, &[(1000, Press(Open)), (1010, Release(Open))]);

    assert_eq!(result, [(1000, OPENING), (1010, OFF)]);
}
