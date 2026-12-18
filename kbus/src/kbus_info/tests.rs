use std::assert_matches;

use rstest::rstest;

use super::*;
use crate::ImageError;

#[rstest]
#[case::empty(0)]
#[case::home(24)]
#[case::maximum(255)]
fn accepts_reported_count(#[case] count: u16) {
    assert_eq!(
        Status::new(count, 0, 0, 0).unwrap().terminal_count,
        usize::from(count)
    );
}

#[test]
fn rejects_count_above_capacity() {
    assert_matches!(
        Status::new(256, 0, 0, 0),
        Err(Error::ModuleCount {
            source_name: "GetStatus",
            expected: 255,
            actual: 256
        })
    );
}

#[test]
fn bus_fault_preserves_diagnostics_before_using_count() {
    assert_matches!(
        Status::new(u16::MAX, 4, 17, 3),
        Err(Error::BusFault {
            code: 4,
            argument: 17,
            position: 3
        })
    );
}

fn input(offset: u16) -> Terminal {
    Terminal {
        channels: 2,
        input_offset: offset,
        input_size: 2,
        output_offset: 0,
        output_size: 0,
    }
}

#[rstest]
#[case::missing_type(1, 2, "GetTerminalList", 1)]
#[case::extra_type(3, 2, "GetTerminalList", 3)]
#[case::missing_record(2, 1, "GetTerminalInfo", 1)]
#[case::extra_record(2, 3, "GetTerminalInfo", 3)]
fn rejects_inconsistent_counts(
    #[case] types: usize,
    #[case] records: u16,
    #[case] source: &str,
    #[case] reported: usize,
) {
    let result = build_rail(2, &vec![0x8201; types], (0..records).map(|i| input(2 * i)));
    assert_matches!(result,
        Err(Error::ModuleCount { source_name, expected: 2, actual })
        if source_name == source && actual == reported
    );
}

#[test]
fn preserves_physical_order_channel_count_and_bit_offsets() {
    let mixed = Terminal {
        channels: 4,
        input_offset: 2,
        input_size: 32,
        output_offset: 7,
        output_size: 16,
    };
    let rail = build_rail(2, &[0x1234, 0x8201], [mixed, input(0)].into_iter()).unwrap();
    assert_eq!(
        rail.modules(),
        &[
            Module {
                type_code: 0x1234,
                channel_count: 4,
                inputs: ProcessRegion::new(2, 32),
                outputs: ProcessRegion::new(7, 16),
            },
            Module {
                type_code: 0x8201,
                channel_count: 2,
                inputs: ProcessRegion::new(0, 2),
                outputs: ProcessRegion::default(),
            },
        ]
    );
    assert_eq!(rail.input_bits(), 34);
    assert_eq!(rail.output_bits(), 23);
}

#[test]
fn rejects_overlapping_terminal_regions() {
    assert_matches!(
        build_rail(2, &[0x8201, 0x8201], [input(0), input(1)].into_iter()),
        Err(Error::Image(ImageError::Overlap(1)))
    );
}
