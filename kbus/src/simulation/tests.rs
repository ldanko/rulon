use std::{assert_matches, sync::mpsc, thread};

use rstest::{fixture, rstest};

use super::*;
use crate::{ImageError, Module, ProcessRegion};

#[fixture]
fn rail() -> Rail {
    Rail::from_modules([Module {
        type_code: 0,
        channel_count: 16,
        inputs: ProcessRegion::new(2, 8),
        outputs: ProcessRegion::new(2, 8),
    }])
    .unwrap()
}

#[rstest]
fn cycle_exchanges_independent_images(rail: Rail) {
    let (mut bus, controller) = KBus::simulated(rail.clone());
    assert_eq!(bus.rail(), &rail);
    controller.set_input_bit(2, true).unwrap();
    bus.module_mut(0)
        .unwrap()
        .outputs_mut()
        .write_bit(7, true)
        .unwrap();
    assert!(bus.outputs().read_bit(9).unwrap());
    assert!(!controller.get_output_bit(9).unwrap());
    assert!(!bus.inputs().read_bit(2).unwrap());

    bus.trigger_bus_cycle().unwrap();
    assert!(bus.module(0).unwrap().inputs().read_bit(0).unwrap());
    assert!(controller.get_output_bit(9).unwrap());
    assert!(!controller.get_output_bit(2).unwrap());
    assert!(!bus.inputs().read_bit(9).unwrap());

    controller.set_input_bit(2, false).unwrap();
    assert!(bus.inputs().read_bit(2).unwrap());
    bus.trigger_bus_cycle().unwrap();
    assert!(!bus.inputs().read_bit(2).unwrap());
    assert!(controller.get_output_bit(9).unwrap());
}

#[rstest]
#[case::between_cycles(false, &[false, false])]
#[case::one_cycle(true, &[false, true, false])]
fn observer_samples_every_cycle(rail: Rail, #[case] separate: bool, #[case] expected: &[bool]) {
    let (mut bus, controller) = KBus::simulated(rail);
    let (tx, rx) = mpsc::channel();
    bus.on_cycle(move |image| {
        let value = image.outputs().read_bit(2).unwrap();
        assert_eq!(controller.get_output_bit(2).unwrap(), value);
        tx.send(value).unwrap();
    })
    .unwrap();

    bus.trigger_bus_cycle().unwrap();
    bus.outputs_mut().write_bit(2, true).unwrap();
    if separate {
        bus.trigger_bus_cycle().unwrap();
    }
    bus.outputs_mut().write_bit(2, false).unwrap();
    bus.trigger_bus_cycle().unwrap();
    assert_eq!(rx.try_iter().collect::<Vec<_>>(), expected);
}

#[rstest]
fn observer_can_prepare_the_next_input(rail: Rail) {
    let (mut bus, controller) = KBus::simulated(rail);
    controller.set_input_bit(2, true).unwrap();
    bus.on_cycle(move |image| {
        controller
            .set_input_bit(2, !image.inputs().read_bit(2).unwrap())
            .unwrap();
    })
    .unwrap();
    for expected in [true, false, true] {
        bus.trigger_bus_cycle().unwrap();
        assert_eq!(bus.inputs().read_bit(2).unwrap(), expected);
    }
}

#[rstest]
fn identical_rails_have_independent_state(rail: Rail) {
    let (mut first, first_device) = KBus::simulated(rail.clone());
    let (mut second, second_device) = KBus::simulated(rail);
    first_device.set_input_bit(2, true).unwrap();
    second_device.set_input_bit(2, false).unwrap();
    first.outputs_mut().write_bit(2, true).unwrap();
    let task = thread::spawn(move || {
        first.trigger_bus_cycle().unwrap();
        assert!(first.inputs().read_bit(2).unwrap());
    });
    second.trigger_bus_cycle().unwrap();
    task.join().unwrap();
    assert!(!second.inputs().read_bit(2).unwrap());
    assert!(!second_device.get_output_bit(2).unwrap());
    assert!(first_device.get_output_bit(2).unwrap());
}

#[cfg(feature = "hardware")]
#[rstest]
fn simulated_bus_rejects_dal_sessions(rail: Rail) {
    let (mut bus, _) = KBus::simulated(rail);
    assert_matches!(bus.start(), Err(Error::Unimplemented));
    assert_matches!(bus.reader(), Err(Error::Unimplemented));
    assert_matches!(bus.writer(), Err(Error::Unimplemented));
    bus.trigger_bus_cycle().unwrap();
}

#[rstest]
fn controller_rejects_out_of_range_bits(rail: Rail) {
    let (mut bus, controller) = KBus::simulated(rail);
    assert_matches!(
        controller.set_input_bit(10, true),
        Err(Error::Image(ImageError::BitRange {
            offset: 10,
            bits: 10
        }))
    );
    assert_matches!(
        controller.get_output_bit(10),
        Err(Error::Image(ImageError::BitRange {
            offset: 10,
            bits: 10
        }))
    );
    bus.trigger_bus_cycle().unwrap();
    assert!(!bus.inputs().read_bit(9).unwrap());
}
