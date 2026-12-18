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
    image.outputs_mut().fill(true);
    let mut module = image.module_mut(1).unwrap();
    module
        .outputs_mut()
        .copy_from_bitslice([0x42u8, 0].view_bits::<Lsb0>());
    module.outputs_mut()[8..].copy_from_bitslice([0x81u8].view_bits::<Lsb0>());
    assert_eq!(module.outputs(), [0x42u8, 0x81].view_bits::<Lsb0>());
    let expected = !(0xffff_u32 << start) | (0x8142 << start);
    assert_eq!(
        image.outputs(),
        expected.to_le_bytes()[..3].view_bits::<Lsb0>()
    );
    image.outputs_mut().set(start + 7, true);
    assert!(image.module(1).unwrap().outputs()[7]);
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
    assert_eq!(image.inputs().len(), start + 8);
    image.inputs.set(absolute_bit, true);
    assert_eq!(
        image.module(1).unwrap().inputs(),
        [0x20u8].view_bits::<Lsb0>()
    );
    let mut module = image.module_mut(1).unwrap();
    assert!(module.inputs()[5]);
    assert!(module.outputs_mut().is_empty());
}

#[fixture]
#[track_caller]
fn adjacent_outputs() -> ProcessImage {
    let mut image = ProcessImage::new(Rail::from_modules([output(0, 2), output(2, 14)]).unwrap());
    image
        .outputs_mut()
        .copy_from_bitslice([0x53u8, 0xa2].view_bits::<Lsb0>());
    image
}

#[rstest]
fn short_module_cannot_overwrite_neighbor(mut adjacent_outputs: ProcessImage) {
    let mut first = adjacent_outputs.module_mut(0).unwrap();
    assert_eq!(first.outputs().len(), 2);
    assert!(first.outputs_mut().get_mut(2).is_none());
    assert!(first.inputs().is_empty());
    first.outputs_mut().fill(false);
    assert_eq!(
        adjacent_outputs.outputs(),
        [0x50u8, 0xa2].view_bits::<Lsb0>()
    );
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
    assert_eq!(image.inputs().len(), 24);
    assert_eq!(image.outputs().len(), 24);
    image.module_mut(0).unwrap().outputs_mut().set(0, true);
    assert!(image.outputs()[16]);
    assert!(!image.inputs()[16]);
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
    assert_eq!(image.module(0).unwrap().outputs().len(), 0);
    assert!(image.outputs().is_empty());
}

#[test]
fn transfers_use_whole_bytes_but_expose_only_connected_bits() {
    let mut module = output(0, 10);
    module.inputs = ProcessRegion::new(0, 10);
    let mut image = ProcessImage::new(Rail::from_modules([module]).unwrap());
    image.outputs_mut().fill(true);
    assert_eq!(image.output_bytes(), &[0xff, 0x03]);

    image.publish_inputs(&[0x01, 0xfe]);
    assert_eq!(image.inputs().len(), 10);
    assert!(image.inputs().iter_ones().eq([0, 9]));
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
    assert_eq!(image.inputs().len(), 90);
    assert_eq!(image.outputs().len(), 90);
    image.inputs.set(13, true);
    assert!(image.module(1).unwrap().inputs()[5]);
    image.module_mut(18).unwrap().outputs_mut().set(2, true);
    assert!(image.outputs()[50]);
    image.module_mut(23).unwrap().outputs_mut().set(1, true);
    assert!(image.outputs()[89]);
    assert!(image.outputs_mut().get_mut(90).is_none());
}
