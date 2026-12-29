//! K-Bus loop
//!
//! One thread owns the bus and its process image. The rest of the application
//! receives copies of the channel state.
//!
//! The application has its own state of each input. A change on the bus or
//! a request from the application sets it, and the last change wins.

#[cfg(kbus_hardware)]
use std::io;
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use anyhow::Context;
use kbus::{KBus, ProcessData, ProcessDataView};
#[cfg(not(kbus_hardware))]
use kbus::{Module, ProcessRegion, Rail};
use tokio::sync::{
    mpsc::{UnboundedReceiver, UnboundedSender},
    oneshot,
};
use tokio_util::sync::CancellationToken;
use tracing::info;

use crate::{
    config::DevicesConfig,
    devices::{
        Devices,
        covers::{CoverAction, Covers},
        switches::{SwitchRequest, Switches},
    },
};

#[cfg(all(test, not(kbus_hardware)))]
mod tests;

/// Duration between K-Bus cycles
const CYCLE: Duration = Duration::from_millis(10);

/// Real-time priority of the K-Bus thread
#[cfg(kbus_hardware)]
const PRIORITY: i32 = 40;

/// State of all channels and devices after a bus cycle or a requested change of
/// an input.
#[derive(Debug, Clone)]
pub struct Snapshot {
    /// Inputs as last changed by the bus or the application
    pub inputs: ProcessData,
    /// Requested outputs. The hardware does not confirm them.
    pub outputs: ProcessData,
    /// Devices that work on these channels
    pub devices: Arc<DevicesConfig>,
    /// Switches with their times
    pub switches: Switches,
    /// Covers with their movement
    pub covers: Covers,
}

/// Request from the application to the loop. An unknown number or identifier has
/// no effect, and neither has a request for a disabled device.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Changes the state of an input as if its switch had changed.
    SetInput {
        /// Zero-based input number
        number: usize,
        /// Requested state
        value: bool,
    },
    /// Turns a light on or off.
    SetLight {
        /// Identifier of the light
        id: String,
        /// Requested state
        on: bool,
    },
    /// Turns a switch on or off. A switch in its pause turns on only if the
    /// request overrides the pause.
    SetSwitch {
        /// Identifier of the switch
        id: String,
        /// Requested state
        request: SwitchRequest,
    },
    /// Opens, closes or stops a cover. A cover locked by its buttons only stops.
    ControlCover {
        /// Identifier of the cover
        id: String,
        /// Requested action
        action: CoverAction,
    },
    /// Sets an output, unless a device uses it at that moment.
    SetFreeOutput {
        /// Zero-based output number
        number: usize,
        /// Requested state
        value: bool,
    },
    /// Turns off all outputs that no device uses.
    TurnOffFreeOutputs,
    /// Replaces all devices.
    ReplaceDevices(Devices),
}

/// Creates a rail with 12 input and 12 output modules. In each direction the
/// last module has 2 channels and the others have 8.
#[cfg(not(kbus_hardware))]
fn simulated_rail() -> Result<Rail, anyhow::Error> {
    const LAST: usize = 11;
    let region = |index| ProcessRegion::new(8 * index, if index == LAST { 2 } else { 8 });

    let inputs = (0..=LAST).map(|index| Module {
        type_code: if index == LAST { 0x8201 } else { 0x8801 },
        inputs: region(index),
        outputs: ProcessRegion::default(),
    });
    let outputs = (0..=LAST).map(|index| Module {
        type_code: if index == LAST { 0x8202 } else { 0x8802 },
        inputs: ProcessRegion::default(),
        outputs: region(index),
    });
    let modules: Vec<Module> = inputs.chain(outputs).collect();
    Ok(Rail::from_modules(modules)?)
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
    let bus = KBus::new().context("failed to open K-Bus")?;
    #[cfg(not(kbus_hardware))]
    let (bus, _) = KBus::simulated(simulated_rail()?);

    let rail = bus.rail();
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
    Ok(bus)
}

/// Gives the calling thread a real-time priority.
///
/// Threads that it creates later start with the default policy.
#[cfg(kbus_hardware)]
fn set_realtime_priority() -> Result<(), io::Error> {
    // From linux/sched.h. The libc crate lacks it for glibc.
    const SCHED_RESET_ON_FORK: i32 = 0x4000_0000;

    let param = libc::sched_param {
        sched_priority: PRIORITY,
    };
    // SAFETY: The initialized parameter remains readable for the synchronous call.
    if unsafe { libc::sched_setscheduler(0, libc::SCHED_FIFO | SCHED_RESET_ON_FORK, &param) } == -1
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Exchanges data with the bus until cancellation.
///
/// On hardware this runs under `SCHED_FIFO`. Do not log, access files or wait
/// for other threads here. Receiving a request waits only for a sender that is
/// in the middle of sending.
fn run(
    mut bus: KBus,
    mut devices: Devices,
    mut command_rx: UnboundedReceiver<Command>,
    snapshot_tx: &UnboundedSender<Snapshot>,
    cancellation: &CancellationToken,
) -> Result<(), anyhow::Error> {
    #[cfg(kbus_hardware)]
    bus.start().context("failed to start K-Bus")?;

    let mut sampled = ProcessData::from_bitslice(bus.inputs());
    let mut inputs = sampled.clone();
    let mut previous: Option<Snapshot> = None;
    // Sends the state if it has changed. The first call always sends it.
    let mut report = |inputs: &ProcessData, outputs: &ProcessDataView, devices: &Devices| {
        let changed = previous.as_ref().is_none_or(|previous| {
            previous.inputs != *inputs
                || previous.outputs.as_bitslice() != outputs
                || !Arc::ptr_eq(&previous.devices, devices.config())
                || previous.switches != *devices.switches()
                || previous.covers != *devices.covers()
        });
        if changed {
            let snapshot = Snapshot {
                inputs: inputs.clone(),
                outputs: ProcessData::from_bitslice(outputs),
                devices: devices.config().clone(),
                switches: devices.switches().clone(),
                covers: devices.covers().clone(),
            };
            previous = Some(snapshot.clone());
            // The bus must keep running if the panel is gone.
            let _ = snapshot_tx.send(snapshot);
        }
    };
    let mut started = Instant::now();

    while !cancellation.is_cancelled() {
        bus.trigger_bus_cycle()
            .context("failed to trigger K-Bus cycle")?;

        // Only a changed sample overrides the state, so a requested state stays.
        for (number, value) in bus.inputs().iter().by_vals().enumerate() {
            if sampled[number] != value {
                sampled.set(number, value);
                inputs.set(number, value);
            }
        }
        let now = Instant::now();
        devices.update(now, &inputs, bus.outputs_mut());

        // Each command works on the state left by the previous one.
        while let Ok(command) = command_rx.try_recv() {
            match command {
                Command::SetInput { number, value } => {
                    if let Some(mut input) = inputs.get_mut(number) {
                        input.set(value);
                    }
                    devices.update(now, &inputs, bus.outputs_mut());
                    // The next command may change the input back.
                    report(&inputs, bus.outputs(), &devices);
                }
                Command::SetLight { id, on } => devices.set_light(&id, on, bus.outputs_mut()),
                Command::SetSwitch { id, request } => {
                    devices.set_switch(&id, request, now, bus.outputs_mut());
                }
                Command::ControlCover { id, action } => {
                    devices.control_cover(&id, action, now, bus.outputs_mut());
                }
                Command::SetFreeOutput { number, value } => {
                    devices.set_free_output(number, value, bus.outputs_mut());
                }
                Command::TurnOffFreeOutputs => devices.turn_off_free_outputs(bus.outputs_mut()),
                Command::ReplaceDevices(latest) => {
                    devices.replace(latest, now, &inputs, bus.outputs_mut());
                }
            }
        }

        report(&inputs, bus.outputs(), &devices);

        // A late cycle moves the schedule instead of causing a burst of cycles.
        let now = Instant::now();
        started = (started + CYCLE).max(now);
        thread::sleep(started - now);
    }
    Ok(())
}

/// Starts the K-Bus loop on a dedicated thread.
///
/// On hardware the thread uses `SCHED_FIFO` and the process needs the
/// privilege to set it. The token is cancelled when the thread ends.
///
/// The returned receiver yields the result after the device is closed, or an
/// error if the thread panicked.
///
/// # Errors
///
/// Returns an error if the operating system cannot create the thread.
pub fn spawn(
    bus: KBus,
    devices: Devices,
    command_rx: UnboundedReceiver<Command>,
    snapshot_tx: UnboundedSender<Snapshot>,
    cancellation: CancellationToken,
) -> Result<oneshot::Receiver<Result<(), anyhow::Error>>, anyhow::Error> {
    let (done_tx, done_rx) = oneshot::channel();

    let thread = move || {
        // Stop the application however this thread ends, including a panic.
        let _cancel_on_exit = cancellation.clone().drop_guard();

        #[cfg(kbus_hardware)]
        let result = set_realtime_priority()
            .context("failed to set the K-Bus thread priority")
            .and_then(|()| run(bus, devices, command_rx, &snapshot_tx, &cancellation));
        #[cfg(not(kbus_hardware))]
        let result = run(bus, devices, command_rx, &snapshot_tx, &cancellation);

        // The device is closed by now, so the process may exit after this.
        // The application may have stopped waiting for the result.
        let _ = done_tx.send(result);
    };

    thread::Builder::new()
        .name("kbus".to_owned())
        .spawn(thread)
        .context("failed to spawn K-Bus thread")?;
    Ok(done_rx)
}
