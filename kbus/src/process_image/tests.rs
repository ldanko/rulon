use std::assert_matches;

use rstest::{fixture, rstest};

use super::*;

#[track_caller]
fn output(offset: usize, bits: usize) -> Module {
    Module {
        type_code: 0x8002,
        channel_count: u8::try_from(bits).unwrap(),
        inputs: ProcessRegion::default(),
        outputs: ProcessRegion::new(offset, bits),
    }
}

#[rstest]
#[case::aligned(0)]
#[case::shift_one(1)]
#[case::shift_two(2)]
#[case::shift_three(3)]
#[case::shift_four(4)]
#[case::shift_five(5)]
#[case::shift_six(6)]
#[case::shift_seven(7)]
fn relative_bytes_preserve_both_neighbors(#[case] start: usize) {
    let rail = Rail::from_modules([
        output(0, start),
        output(start, 16),
        output(start + 16, 8 - start),
    ])
    .unwrap();
    let mut image = ProcessImage::new(rail);
    image.outputs_mut().write_bytes(0, &[0xff; 3]).unwrap();
    let mut module = image.module_mut(1).unwrap();
    module.outputs_mut().write_bytes(0, &[0x42, 0]).unwrap();
    module.outputs_mut().write_bytes(1, &[0x81]).unwrap();
    let mut data = [0; 2];
    module.outputs().read_bytes(0, &mut data).unwrap();
    assert_eq!(data, [0x42, 0x81]);
    let mut absolute = [0; 3];
    image.outputs().read_bytes(0, &mut absolute).unwrap();
    let expected = !(0xffff_u32 << start) | (0x8142 << start);
    assert_eq!(absolute, expected.to_le_bytes()[..3]);
    image.outputs_mut().write_bit(start + 7, true).unwrap();
    assert!(image.module(1).unwrap().outputs().read_bit(7).unwrap());
}

#[rstest]
#[case::packed(2, 7)]
#[case::byte_aligned(8, 13)]
fn input_views_follow_reported_offsets(#[case] start: usize, #[case] absolute_bit: usize) {
    let inputs = [ProcessRegion::new(0, 2), ProcessRegion::new(start, 8)];
    let modules = inputs.map(|region| Module {
        type_code: 0x8001,
        channel_count: u8::try_from(region.size_bits).unwrap(),
        inputs: region,
        outputs: ProcessRegion::default(),
    });
    let mut image = ProcessImage::new(Rail::from_modules(modules).unwrap());
    assert_eq!(image.inputs().len_bits(), start + 8);
    image.inputs.set(absolute_bit, true);
    let mut data = [0];
    image
        .module(1)
        .unwrap()
        .inputs()
        .read_bytes(0, &mut data)
        .unwrap();
    assert_eq!(data, [0x20]);
    let mut module = image.module_mut(1).unwrap();
    assert!(module.inputs().read_bit(5).unwrap());
    assert_matches!(
        module.outputs_mut().write_bit(0, true),
        Err(ImageError::BitRange { offset: 0, bits: 0 })
    );
}

#[fixture]
#[track_caller]
fn adjacent_outputs() -> ProcessImage {
    let mut image = ProcessImage::new(Rail::from_modules([output(0, 2), output(2, 14)]).unwrap());
    image.outputs_mut().write_bytes(0, &[0x53, 0xa2]).unwrap();
    image
}

#[track_caller]
fn assert_outputs_unchanged(image: &ProcessImage) {
    let mut data = [0; 2];
    image.outputs().read_bytes(0, &mut data).unwrap();
    assert_eq!(data, [0x53, 0xa2]);
}

#[rstest]
fn short_module_rejects_access_to_neighbor(mut adjacent_outputs: ProcessImage) {
    let mut first = adjacent_outputs.module_mut(0).unwrap();
    assert_matches!(
        first.outputs_mut().write_bit(2, true),
        Err(ImageError::BitRange { offset: 2, bits: 2 })
    );
    assert_matches!(
        first.outputs_mut().write_bytes(0, &[0]),
        Err(ImageError::ByteRange {
            offset: 0,
            len: 1,
            bits: 2
        })
    );
    assert_matches!(
        first.outputs().read_bit(usize::MAX),
        Err(ImageError::BitRange {
            offset: usize::MAX,
            bits: 2
        })
    );
    assert_matches!(
        first.inputs().read_bit(0),
        Err(ImageError::BitRange { offset: 0, bits: 0 })
    );
    assert_outputs_unchanged(&adjacent_outputs);
}

#[rstest]
#[case::partial_last_byte(0)]
#[case::past_complete_bytes(1)]
#[case::overflow(usize::MAX)]
fn invalid_byte_transfers_preserve_both_buffers(
    mut adjacent_outputs: ProcessImage,
    #[case] offset: usize,
) {
    let mut module = adjacent_outputs.module_mut(1).unwrap();
    let mut data = [0x11, 0x22];
    let expected = ImageError::ByteRange {
        offset,
        len: 2,
        bits: 14,
    };
    assert_eq!(
        module.outputs_mut().write_bytes(offset, &[0, 0]),
        Err(expected.clone())
    );
    assert_eq!(
        module.outputs().read_bytes(offset, &mut data),
        Err(expected)
    );
    assert_eq!(data, [0x11, 0x22]);
    assert_outputs_unchanged(&adjacent_outputs);
}

#[rstest]
#[case::one_past_end(2)]
#[case::maximum_index(usize::MAX)]
fn unknown_module_reports_index(mut adjacent_outputs: ProcessImage, #[case] index: usize) {
    assert_matches!(adjacent_outputs.module(index), Err(ImageError::NoModule(i)) if i == index);
    assert_matches!(adjacent_outputs.module_mut(index), Err(ImageError::NoModule(i)) if i == index);
}

#[test]
fn layout_preserves_physical_order_and_independent_directions() {
    // WAGO 750-1506 channel layout. The type code is a test placeholder.
    let mixed = Module {
        type_code: 0,
        channel_count: 16,
        inputs: ProcessRegion::new(16, 8),
        outputs: ProcessRegion::new(16, 8),
    };
    let mut image = ProcessImage::new(Rail::from_modules([mixed, output(0, 2)]).unwrap());
    assert_eq!(image.rail().modules()[0], mixed);
    assert_eq!(image.inputs().len_bits(), 24);
    assert_eq!(image.outputs().len_bits(), 24);
    image
        .module_mut(0)
        .unwrap()
        .outputs_mut()
        .write_bit(0, true)
        .unwrap();
    assert!(image.outputs().read_bit(16).unwrap());
    assert!(!image.inputs().read_bit(16).unwrap());
}

#[rstest]
#[case::partial_overlap(output(0, 9))]
#[case::identical_offsets(output(8, 2))]
fn layout_rejects_overlaps(#[case] other: Module) {
    assert_matches!(
        Rail::from_modules([output(8, 8), other]),
        Err(ImageError::Overlap(8))
    );
}

#[rstest]
#[case::end_overflows(usize::MAX)]
#[case::unrepresentable_span(usize::MAX - 1)]
fn layout_rejects_invalid_regions(#[case] offset: usize) {
    let module = output(offset, 1);
    assert_matches!(
        Rail::from_modules([module]),
        Err(ImageError::InvalidRegion(region)) if region == module.outputs
    );
}

#[test]
fn empty_directions_ignore_unused_offsets() {
    let image = ProcessImage::new(Rail::from_modules([output(usize::MAX, 0)]).unwrap());
    assert_eq!(image.module(0).unwrap().outputs().len_bits(), 0);
    image.outputs().read_bytes(0, &mut []).unwrap();
    assert_matches!(
        image.outputs().read_bit(0),
        Err(ImageError::BitRange { offset: 0, bits: 0 })
    );
}

#[test]
fn home_rail_maps_office_channels() {
    let mut modules = Vec::with_capacity(24);
    for input in [true, false] {
        for index in 0..12 {
            let count: u8 = if index == 11 { 2 } else { 8 };
            let region = ProcessRegion::new(index * 8, usize::from(count));
            modules.push(Module {
                type_code: 0x8000 | (u16::from(count) << 8) | if input { 1 } else { 2 },
                channel_count: count,
                inputs: if input {
                    region
                } else {
                    ProcessRegion::default()
                },
                outputs: if input {
                    ProcessRegion::default()
                } else {
                    region
                },
            });
        }
    }
    let mut image = ProcessImage::new(Rail::from_modules(modules).unwrap());
    assert_eq!(image.rail().modules().len(), 24);
    assert_eq!(image.inputs().len_bits(), 90);
    assert_eq!(image.outputs().len_bits(), 90);
    image.inputs.set(13, true);
    assert!(image.module(1).unwrap().inputs().read_bit(5).unwrap());
    image
        .module_mut(18)
        .unwrap()
        .outputs_mut()
        .write_bit(2, true)
        .unwrap();
    assert!(image.outputs().read_bit(50).unwrap());
    image
        .module_mut(23)
        .unwrap()
        .outputs_mut()
        .write_bit(1, true)
        .unwrap();
    assert!(image.outputs().read_bit(89).unwrap());
    assert_matches!(
        image.outputs_mut().write_bit(90, true),
        Err(ImageError::BitRange {
            offset: 90,
            bits: 90
        })
    );
}
