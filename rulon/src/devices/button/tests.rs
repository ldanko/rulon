use kbus::bitvec::prelude::*;
use rstest::rstest;

use super::*;

#[rstest]
#[case::only_a_press_counts(
    &[false, true, true, false, true],
    &[false, true, false, false, true]
)]
#[case::held_during_startup(&[true, true, false, true], &[false, false, false, true])]
fn update_reports_presses(#[case] states: &[bool], #[case] expected: &[bool]) {
    let mut button = Button::new(1);
    let mut inputs = bitbox![u8, Lsb0; 0; 2];

    let presses: Vec<bool> = states
        .iter()
        .map(|&state| {
            inputs.set(1, state);
            button.update(&inputs)
        })
        .collect();

    assert_eq!(presses, expected);
}
