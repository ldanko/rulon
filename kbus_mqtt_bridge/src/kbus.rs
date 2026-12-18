//! KBUS communication module for PFC200 devices
//!
//! This module provides functionality for interfacing with the WAGO PFC200 KBUS system.
//! It handles bidirectional communication with digital I/O modules connected to the controller,
//! providing a thread-safe way to read from and write to digital channels.

use std::time::Duration;

use anyhow::Context;
use bitvec::prelude::*;
use kbus::KBus;
#[cfg(not(kbus_hardware))]
use kbus::{Controller, Module, ProcessRegion, Rail};
use serde::{Deserialize, Serialize};
use tokio::{
    sync::mpsc::{UnboundedReceiver, UnboundedSender},
    time::{MissedTickBehavior, interval},
};
use tokio_util::sync::CancellationToken;
use tracing::{error, info, info_span, instrument, warn};

#[cfg(all(feature = "real-kbus", not(kbus_hardware)))]
compile_error!("real-kbus requires the hardware environment. Source env-kbus.sh first.");
#[cfg(all(feature = "mock-kbus", kbus_hardware))]
compile_error!("mock-kbus cannot be used with kbus_hardware.");

#[cfg(all(test, not(kbus_hardware)))]
mod tests;

/// Maximum number of digital input channels to monitor
const INPUT_SIZE: usize = 90;
/// Maximum number of digital output channels
const OUTPUT_SIZE: usize = 90;
/// Duration between K-Bus cycles
const KBUS_CYCLE: Duration = Duration::from_millis(10);

/// Represents a digital I/O event on the KBUS system.
///
/// This structure is used to communicate events between the KBUS hardware
/// and the application, representing both input and output signals.
#[derive(Debug, Serialize, Deserialize)]
pub struct KBusEvent {
    /// The channel number (0-based) on which the event occurred.
    pub channel: u16,
    /// The boolean state of the channel (true = ON, false = OFF).
    pub value: bool,
}

#[cfg(not(kbus_hardware))]
fn simulated_bus() -> anyhow::Result<(KBus, Controller)> {
    // The bridge uses flat addresses. These synthetic modules only define spans.
    let rail = Rail::from_modules([
        Module {
            type_code: 0,
            channel_count: INPUT_SIZE.try_into()?,
            inputs: ProcessRegion::new(0, INPUT_SIZE),
            outputs: ProcessRegion::default(),
        },
        Module {
            type_code: 0,
            channel_count: OUTPUT_SIZE.try_into()?,
            inputs: ProcessRegion::default(),
            outputs: ProcessRegion::new(0, OUTPUT_SIZE),
        },
    ])?;
    Ok(KBus::simulated(rail))
}

#[cfg(not(kbus_hardware))]
fn read_inputs(bus: &KBus, buffer: &mut [u8]) -> anyhow::Result<()> {
    let inputs = bus.inputs();
    let full_bytes = INPUT_SIZE / 8;
    let (bytes, tail) = buffer
        .split_at_mut_checked(full_bytes)
        .context("input buffer is too short")?;
    let tail = tail
        .view_bits_mut::<Lsb0>()
        .get_mut(..INPUT_SIZE % 8)
        .context("missing partial input byte")?;
    inputs.read_bytes(0, bytes)?;
    for (index, mut bit) in tail.iter_mut().enumerate() {
        *bit = inputs.read_bit(full_bytes * 8 + index)?;
    }
    Ok(())
}

async fn kbus_loop(
    mut kbus: KBus,
    input_tx: UnboundedSender<KBusEvent>,
    mut kbus_output_rx: UnboundedReceiver<KBusEvent>,
    cancellation_token: CancellationToken,
) -> Result<(), anyhow::Error> {
    info!("starting K-Bus task");

    let mut interval = interval(KBUS_CYCLE);
    interval.set_missed_tick_behavior(MissedTickBehavior::Delay);

    #[cfg(kbus_hardware)]
    kbus.start().context("failed to start K-Bus instance")?;

    // Double buffer setup for change detection
    // Using two bit vectors to detect changes between KBUS cycles
    let mut buffers = [
        bitvec![u8, Lsb0; 0; INPUT_SIZE],
        bitvec![u8, Lsb0; 0; INPUT_SIZE],
    ];

    // Index of the current buffer (toggles between 0 and 1)
    let mut current_buffer = 0;

    // Main processing loop - runs until cancellation is requested
    loop {
        tokio::select! {
            // Wait for next cycle (100 Hz frequency)
            _ = interval.tick() => {
                // Trigger a hardware bus cycle - reads inputs and writes outputs
                kbus.trigger_bus_cycle()
                    .context("failed to trigger K-Bus cycle")?;

                let _in_span = info_span!("in").entered();

                // Get the current and previous buffer indices using XOR toggle pattern
                let current = current_buffer;
                let old = current ^ 1; // XOR with 1 toggles between 0 and 1
                current_buffer = old; // Swap for next iteration

                // Read the current state of all input channels into the current buffer
                #[cfg(kbus_hardware)]
                kbus.reader().context("failed to create K-Bus reader")?
                    .read_bytes(0, buffers[current].as_raw_mut_slice())
                    .context("failed to read from K-Bus")?;
                #[cfg(not(kbus_hardware))]
                read_inputs(&kbus, buffers[current].as_raw_mut_slice())
                    .context("failed to read from K-Bus")?;

                // Compare current and previous buffer to detect changes
                // Create a temporary bitvec to hold the differences
                let mut diff_bits = buffers[current].clone();
                // XOR with old buffer to find differences (1 means bit changed)
                diff_bits ^= &buffers[old];

                // Iterate through set bits in the diff_bits (only process changed bits)
                for i in diff_bits.iter_ones() {
                    // Create and send event for changed channel
                    let event = KBusEvent {
                        channel: u16::try_from(i).context("K-Bus input index exceeds u16")?,
                        value: buffers[current][i],
                    };
                    info!(?event);
                    input_tx
                        .send(event)
                        .context("K-Bus input processing channel closed")?;
                }
            },
            event = kbus_output_rx.recv() => {
                let _out_span = info_span!("out").entered();

                let Some(event) = event else {
                    error!("K-Bus output channel closed");
                    break;
                };

                info!(?event);

                if usize::from(event.channel) < OUTPUT_SIZE {
                    #[cfg(kbus_hardware)]
                    kbus.writer().context("failed to create K-Bus writer")?
                        .write_bool(u32::from(event.channel), event.value)
                        .context("failed to write to K-Bus")?;
                    #[cfg(not(kbus_hardware))]
                    kbus.outputs_mut().write_bit(usize::from(event.channel), event.value)
                        .context("failed to stage K-Bus output")?;
                } else {
                    warn!(
                        "Ignoring output event for invalid channel {}: maximum supported channel is {}",
                        event.channel,
                        OUTPUT_SIZE - 1
                    );
                }
            }
            _ = cancellation_token.cancelled() => break,
        }
    }
    Ok(())
}

/// Entry point task function for KBUS communication.
///
/// This wrapper function provides instrumentation and error handling around the main
/// KBUS implementation. It calls the `kbus_loop` function which handles the core
/// KBUS operations, and manages error reporting and cancellation.
///
/// # Arguments
///
/// * `input_tx` - Channel for sending input events detected on the KBUS to the application
/// * `kbus_output_rx` - Channel for receiving output events from the application to write to KBUS
/// * `cancellation_token` - Token to signal when this task should terminate
#[instrument(name = "kbus", skip_all)]
pub async fn kbus_task(
    input_tx: UnboundedSender<KBusEvent>,
    kbus_output_rx: UnboundedReceiver<KBusEvent>,
    cancellation_token: CancellationToken,
) -> Result<(), anyhow::Error> {
    let _cancel_on_exit = cancellation_token.clone().drop_guard();
    #[cfg(kbus_hardware)]
    let bus = KBus::new().context("failed to create K-Bus instance")?;
    #[cfg(not(kbus_hardware))]
    let (bus, _) = simulated_bus()?;
    kbus_loop(bus, input_tx, kbus_output_rx, cancellation_token).await
}
