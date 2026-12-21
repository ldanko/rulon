//! KBUS communication module for PFC200 devices
//!
//! This module provides functionality for interfacing with the WAGO PFC200 KBUS system.
//! It handles bidirectional communication with digital I/O modules connected to the controller,
//! providing a thread-safe way to read from and write to digital channels.

use std::{
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, bail};
use bitvec::prelude::*;
use kbus::KBus;
#[cfg(not(kbus_hardware))]
use kbus::{Controller, Module, ProcessRegion, Rail};
use serde::{Deserialize, Serialize};
use tokio::sync::{
    mpsc::{UnboundedReceiver, UnboundedSender, error::TryRecvError},
    oneshot,
};
use tokio_util::sync::CancellationToken;
use tracing::info;

#[cfg(kbus_hardware)]
use crate::utils::{KBUS_MAINPRIO, SchedPolicy, configure_thread_scheduler};

#[cfg(all(feature = "real-kbus", not(kbus_hardware)))]
compile_error!("real-kbus requires the hardware environment. Source env-kbus.sh first.");
#[cfg(all(feature = "mock-kbus", kbus_hardware))]
compile_error!("mock-kbus cannot be used with kbus_hardware.");

#[cfg(all(test, not(kbus_hardware)))]
mod tests;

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
    const CHANNELS: usize = 90;

    // The bridge uses flat addresses. These synthetic modules only define spans.
    let rail = Rail::from_modules([
        Module {
            type_code: 0,
            inputs: ProcessRegion::new(0, CHANNELS),
            outputs: ProcessRegion::default(),
        },
        Module {
            type_code: 0,
            inputs: ProcessRegion::default(),
            outputs: ProcessRegion::new(0, CHANNELS),
        },
    ])?;
    Ok(KBus::simulated(rail))
}

/// Opens the bus and logs the detected modules.
///
/// Call this from a thread with the default scheduling policy, because threads
/// created by the DAL inherit it.
///
/// # Errors
///
/// Returns an error if the bus cannot be opened or its layout is invalid.
pub fn open_bus() -> Result<KBus, anyhow::Error> {
    #[cfg(kbus_hardware)]
    let bus = KBus::new().context("failed to create K-Bus instance")?;
    #[cfg(not(kbus_hardware))]
    let (bus, _) = simulated_bus()?;
    log_layout(&bus);
    Ok(bus)
}

fn log_layout(kbus: &KBus) {
    let rail = kbus.rail();
    info!(
        simulated = !cfg!(kbus_hardware),
        modules = rail.modules().len(),
        input_bits = rail.input_bits(),
        output_bits = rail.output_bits(),
        "K-Bus opened"
    );
    for (index, module) in rail.modules().iter().enumerate() {
        info!(position = index + 1, ?module, "K-Bus module");
    }
}

/// Returns the start of the next cycle and how long to sleep until then.
///
/// A late cycle moves the schedule instead of causing a burst of cycles.
fn next_cycle(started: Instant, now: Instant) -> (Instant, Duration) {
    let next = (started + KBUS_CYCLE).max(now);
    (next, next - now)
}

/// Exchanges data with the bus until cancellation.
///
/// On hardware this runs under `SCHED_FIFO`. Do not log, access files or wait
/// for other threads here. Tokio channels are deliberate: `try_recv` from the
/// standard library can spin until a preempted sender finishes, which never
/// happens on a single core when the receiver has a real-time priority.
fn kbus_loop(
    mut kbus: KBus,
    input_tx: UnboundedSender<KBusEvent>,
    mut kbus_output_rx: UnboundedReceiver<KBusEvent>,
    cancellation_token: CancellationToken,
) -> Result<(), anyhow::Error> {
    #[cfg(kbus_hardware)]
    kbus.start().context("failed to start K-Bus instance")?;

    let mut previous = bitvec![u8, Lsb0; 0; kbus.inputs().len()];
    let mut started = Instant::now();

    while !cancellation_token.is_cancelled() {
        loop {
            match kbus_output_rx.try_recv() {
                Ok(event) => {
                    // The MQTT side reports channels that the bus does not have.
                    if let Some(mut output) = kbus.outputs_mut().get_mut(usize::from(event.channel))
                    {
                        *output = event.value;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => bail!("K-Bus output channel closed"),
            }
        }

        // Trigger a hardware bus cycle - reads inputs and writes outputs
        kbus.trigger_bus_cycle()
            .context("failed to trigger K-Bus cycle")?;

        let current = kbus.inputs();

        // Reuse the old sample as the change mask.
        previous ^= current;
        for i in previous.iter_ones() {
            // Create and send event for changed channel
            let event = KBusEvent {
                channel: u16::try_from(i).context("K-Bus input index exceeds u16")?,
                value: current[i],
            };
            input_tx
                .send(event)
                .context("K-Bus input processing channel closed")?;
        }
        previous.copy_from_bitslice(current);

        let (next, idle) = next_cycle(started, Instant::now());
        started = next;
        thread::sleep(idle);
    }
    Ok(())
}

/// Starts K-Bus communication on a dedicated thread.
///
/// On hardware the thread uses `SCHED_FIFO` with priority 40
/// and the process needs the privilege to set it. The simulated bus runs with
/// the default policy. The token is cancelled when the thread ends.
///
/// The returned receiver yields the result after the device is closed, or an
/// error if the thread panicked.
///
/// # Arguments
///
/// * `bus` - Bus opened with [`open_bus`]
/// * `input_tx` - Channel for sending input events detected on the KBUS to the application
/// * `kbus_output_rx` - Channel for receiving output events from the application to write to KBUS
/// * `cancellation_token` - Token to signal when this thread should terminate
///
/// # Errors
///
/// Returns an error if the operating system cannot create the thread.
pub fn spawn_kbus(
    bus: KBus,
    input_tx: UnboundedSender<KBusEvent>,
    kbus_output_rx: UnboundedReceiver<KBusEvent>,
    cancellation_token: CancellationToken,
) -> Result<oneshot::Receiver<Result<(), anyhow::Error>>, anyhow::Error> {
    let (done_tx, done_rx) = oneshot::channel();

    let run = move || {
        // Stop the application however this thread ends, including a panic.
        let _cancel_on_exit = cancellation_token.clone().drop_guard();

        let run_bus = || {
            #[cfg(kbus_hardware)]
            configure_thread_scheduler(SchedPolicy::Fifo, KBUS_MAINPRIO)
                .context("failed to set the K-Bus thread priority")?;
            kbus_loop(bus, input_tx, kbus_output_rx, cancellation_token)
        };
        // The device is closed by now, so the process may exit after this.
        // The application may have stopped waiting for the result.
        let _ = done_tx.send(run_bus());
    };

    thread::Builder::new()
        .name("kbus".to_owned())
        .spawn(run)
        .context("failed to spawn K-Bus thread")?;
    Ok(done_rx)
}
