use std::slice;

use kbus::bitvec::prelude::*;
use rstest::rstest;

use super::*;

/// States of the opening and the closing output
const OPENING: [bool; 2] = [true, false];
const CLOSING: [bool; 2] = [false, true];
const OFF: [bool; 2] = [false, false];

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
        direction_pause_ms,
        note: None,
    }
}

/// Sends requests to a cover and moves the clock by 10 ms at a time for
/// a minute. A request has its time in milliseconds.
///
/// Returns the times of all changes of the outputs and the states after them.
fn changes(config: &CoverConfig, requests: &[(u64, CoverAction)]) -> Vec<(u64, [bool; 2])> {
    let mut covers = Covers::new(slice::from_ref(config));
    let mut outputs = bitbox![u8, Lsb0; 0; 8];
    let start = Instant::now();
    let mut changes = Vec::new();
    let mut previous = OFF;
    for millis in (0..60_000).step_by(10) {
        let now = start + Duration::from_millis(millis);
        covers.update(now, &mut outputs);
        for (_, action) in requests.iter().filter(|(time, _)| *time == millis) {
            covers.control(&config.id, *action, now, &mut outputs);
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
    &[(1000, CoverAction::Open)],
    &[(1000, OPENING), (33_000, OFF)]
)]
#[case::whole_way_closed(
    &[(1000, CoverAction::Close)],
    &[(1000, CLOSING), (13_000, OFF)]
)]
#[case::repeated_request_does_not_extend(
    &[(1000, CoverAction::Close), (9000, CoverAction::Close)],
    &[(1000, CLOSING), (13_000, OFF)]
)]
#[case::stop(
    &[(1000, CoverAction::Open), (3000, CoverAction::Stop)],
    &[(1000, OPENING), (3000, OFF)]
)]
#[case::stop_at_rest(&[(1000, CoverAction::Stop)], &[])]
#[case::other_direction(
    &[(1000, CoverAction::Open), (3000, CoverAction::Close)],
    &[(1000, OPENING), (3000, OFF), (3600, CLOSING), (15_600, OFF)]
)]
#[case::other_direction_after_a_stop(
    &[(1000, CoverAction::Open), (3000, CoverAction::Stop), (3400, CoverAction::Close)],
    &[(1000, OPENING), (3000, OFF), (3600, CLOSING), (15_600, OFF)]
)]
#[case::other_direction_long_after_a_stop(
    &[(1000, CoverAction::Open), (3000, CoverAction::Stop), (5000, CoverAction::Close)],
    &[(1000, OPENING), (3000, OFF), (5000, CLOSING), (17_000, OFF)]
)]
#[case::same_direction_after_a_stop(
    &[(1000, CoverAction::Close), (3000, CoverAction::Stop), (3100, CoverAction::Close)],
    &[(1000, CLOSING), (3000, OFF), (3100, CLOSING), (15_100, OFF)]
)]
#[case::stop_during_the_pause(
    &[(1000, CoverAction::Open), (3000, CoverAction::Close), (3300, CoverAction::Stop)],
    &[(1000, OPENING), (3000, OFF)]
)]
#[case::first_request_waits_for_the_pause(
    &[(0, CoverAction::Close)],
    &[(600, CLOSING), (12_600, OFF)]
)]
fn cover_moves_on_request(
    #[case] requests: &[(u64, CoverAction)],
    #[case] expected: &[(u64, [bool; 2])],
) {
    assert_eq!(changes(&cover(600), requests), expected);
}

#[test]
fn extreme_times_do_not_stop_the_loop() {
    let mut config = cover(u32::MAX);
    config.travel_open_seconds = 1e19;
    config.travel_margin_seconds = 1e19;
    let requests = [(1000, CoverAction::Open), (2000, CoverAction::Close)];

    // The first movement waits for the pause of 49 days.
    assert_eq!(changes(&config, &requests), []);

    config.direction_pause_ms = 600;
    let result = changes(&config, &requests[..1]);
    assert_eq!(result, [(1000, OPENING)]);
}

#[test]
fn pause_has_the_configured_length() {
    let requests = [(1000, CoverAction::Close), (2000, CoverAction::Open)];

    let result = changes(&cover(1500), &requests);

    assert_eq!(result[1..3], [(2000, OFF), (3500, OPENING)]);
}
