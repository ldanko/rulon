//! Application state and operations
//!
//! The API and MCP use the same operations. This module exchanges messages
//! with the K-Bus thread and shares no lock with it.

use std::{path::PathBuf, sync::Arc};

use kbus::{ProcessData, Rail};
use thiserror::Error;
use tokio::{
    runtime::Handle,
    sync::{
        Mutex, broadcast,
        mpsc::{UnboundedReceiver, UnboundedSender},
        watch,
    },
    task::spawn_blocking,
};
use tokio_stream::{
    Stream, StreamExt, once,
    wrappers::{BroadcastStream, WatchStream},
};
use tracing::error;

use crate::{
    config::{DevicesConfig, InvalidSetting, LightConfig},
    devices::{Devices, lights::LightState},
    kbus::{Command, Snapshot},
};

#[cfg(test)]
mod tests;

/// How many snapshots a slow receiver of [`App::snapshots`] may leave waiting.
/// The K-Bus loop needs at least 160 ms to fill it with changes from the bus.
const SNAPSHOT_CAPACITY: usize = 16;

/// A failed request to the application.
#[derive(Debug, Error)]
pub enum AppError {
    /// The rail has no input with this number.
    #[error("input {0} does not exist")]
    UnknownInput(usize),
    /// The rail has no output with this number.
    #[error("output {0} does not exist")]
    UnknownOutput(usize),
    /// No light has this identifier.
    #[error("light {0:?} does not exist")]
    UnknownLight(String),
    /// The light is disabled in its configuration and cannot be controlled.
    #[error("light {0:?} is disabled")]
    DisabledLight(String),
    /// A setting of a device breaks a rule.
    #[error(transparent)]
    InvalidSetting(#[from] InvalidSetting),
    /// The text is not a valid device file.
    #[error("invalid device file: {0:#}")]
    InvalidDeviceFile(anyhow::Error),
    /// The device file could not be replaced, so nothing has changed.
    #[error("failed to save devices: {0:#}")]
    Save(anyhow::Error),
    /// The K-Bus loop has ended and the application is about to exit.
    #[error("K-Bus loop has stopped")]
    Stopped,
}

/// Returns the position of a light in the configuration.
fn find_light(devices: &DevicesConfig, id: &str) -> Result<usize, AppError> {
    devices
        .lights
        .iter()
        .position(|light| light.id == id)
        .ok_or_else(|| AppError::UnknownLight(id.to_owned()))
}

/// Access to the latest state and to the operations of the application.
#[derive(Clone)]
pub struct App {
    /// Modules detected at startup
    rail: Arc<Rail>,
    /// Latest state of channels and devices
    state: watch::Receiver<Arc<Snapshot>>,
    /// Every state, sent after it becomes the latest one
    snapshots: broadcast::Sender<Arc<Snapshot>>,
    /// File with the devices. The path never changes. The lock protects the
    /// file: it is held from reading the current devices until the loop uses
    /// the new ones, so that simultaneous changes do not overwrite each other.
    devices_file: Arc<Mutex<PathBuf>>,
    commands: UnboundedSender<Command>,
}

impl App {
    /// Waits for the first bus cycle and then follows the state in a new task.
    ///
    /// Returns `None` if the K-Bus loop ends before the first cycle.
    pub async fn start(
        rail: Rail,
        devices_file: PathBuf,
        commands: UnboundedSender<Command>,
        mut snapshots: UnboundedReceiver<Snapshot>,
    ) -> Option<App> {
        let first = snapshots.recv().await?;
        let (state_tx, state) = watch::channel(Arc::new(first));
        let (all_tx, _) = broadcast::channel(SNAPSHOT_CAPACITY);
        let app_tx = all_tx.clone();
        tokio::spawn(async move {
            while let Some(snapshot) = snapshots.recv().await {
                let snapshot = Arc::new(snapshot);
                state_tx.send_replace(snapshot.clone());
                // Nobody may be listening now.
                let _ = all_tx.send(snapshot);
            }
        });
        Some(App {
            rail: Arc::new(rail),
            state,
            snapshots: app_tx,
            devices_file: Arc::new(Mutex::new(devices_file)),
            commands,
        })
    }

    /// Signals the current state at once and then its changes. A slow receiver
    /// skips intermediate changes.
    pub fn changes(&self) -> impl Stream<Item = ()> + use<> {
        WatchStream::new(self.state.clone()).map(|_| ())
    }

    /// Returns the current state and then every later one, so that no short
    /// change is lost. Use [`App::changes`] if only the latest state matters.
    ///
    /// The current state may come twice. A receiver that is more than
    /// `SNAPSHOT_CAPACITY` states behind skips the oldest ones.
    pub fn snapshots(&self) -> impl Stream<Item = Arc<Snapshot>> + use<> {
        // The borrow blocks newer states until the subscription is ready.
        let current = self.state.borrow();
        let later = BroadcastStream::new(self.snapshots.subscribe());
        once(current.clone()).chain(later.filter_map(Result::ok))
    }

    /// Returns the modules on the rail.
    pub fn rail(&self) -> &Rail {
        &self.rail
    }

    /// Returns the state of all inputs.
    pub fn inputs(&self) -> ProcessData {
        self.state.borrow().inputs.clone()
    }

    /// Returns the state of an input.
    ///
    /// # Errors
    ///
    /// Returns an error if the input does not exist.
    pub fn input(&self, number: usize) -> Result<bool, AppError> {
        self.state
            .borrow()
            .inputs
            .get(number)
            .as_deref()
            .copied()
            .ok_or(AppError::UnknownInput(number))
    }

    /// Returns the requested state of all outputs.
    pub fn outputs(&self) -> ProcessData {
        self.state.borrow().outputs.clone()
    }

    /// Returns the requested state of an output.
    ///
    /// # Errors
    ///
    /// Returns an error if the output does not exist.
    pub fn output(&self, number: usize) -> Result<bool, AppError> {
        self.state
            .borrow()
            .outputs
            .get(number)
            .as_deref()
            .copied()
            .ok_or(AppError::UnknownOutput(number))
    }

    /// Requests a change of an input, as if its switch had changed.
    ///
    /// The new state is visible after the next bus cycle.
    ///
    /// # Errors
    ///
    /// Returns an error if the input does not exist or the loop has stopped.
    pub fn set_input(&self, number: usize, value: bool) -> Result<(), AppError> {
        self.input(number)?;
        self.send(Command::SetInput { number, value })
    }

    /// Requests a change of an output that no device uses.
    ///
    /// The K-Bus loop ignores the request if a device uses the output when the
    /// request is executed.
    ///
    /// # Errors
    ///
    /// Returns an error if the output does not exist or the loop has stopped.
    pub fn set_free_output(&self, number: usize, value: bool) -> Result<(), AppError> {
        self.output(number)?;
        self.send(Command::SetFreeOutput { number, value })
    }

    /// Requests to turn off all outputs that no device uses.
    ///
    /// # Errors
    ///
    /// Returns an error if the loop has stopped.
    pub fn turn_off_free_outputs(&self) -> Result<(), AppError> {
        self.send(Command::TurnOffFreeOutputs)
    }

    /// Returns the state of all lights at the time of the call.
    pub fn lights(&self) -> impl Iterator<Item = LightState> + use<> {
        // A borrow kept by the iterator would block newer states.
        let state = self.state.borrow().clone();
        (0..state.devices.lights.len())
            .map(move |index| LightState::new(&state.devices.lights[index], &state.outputs))
    }

    /// Requests to turn a light on or off.
    ///
    /// The new state is visible after the next bus cycle.
    ///
    /// # Errors
    ///
    /// Returns an error if the light does not exist or is disabled, or the loop
    /// has stopped.
    pub fn set_light(&self, id: &str, on: bool) -> Result<(), AppError> {
        let devices = self.state.borrow().devices.clone();
        if !devices.lights[find_light(&devices, id)?].enabled {
            return Err(AppError::DisabledLight(id.to_owned()));
        }
        self.send(Command::SetLight {
            id: id.to_owned(),
            on,
        })
    }

    /// Adds a light, saves it and starts to control it.
    ///
    /// # Errors
    ///
    /// Returns an error if a setting is invalid, the file cannot be saved or
    /// the loop has stopped.
    pub async fn add_light(&self, light: LightConfig) -> Result<(), AppError> {
        self.change_devices(move |devices, input_bits, output_bits| {
            light.check(&devices.lights, input_bits, output_bits)?;
            devices.lights.push(light);
            Ok(())
        })
        .await
    }

    /// Replaces the configuration of a light, saves it and applies it.
    ///
    /// The light keeps its state, unless it moves to another output or is
    /// disabled. The previous output is then turned off.
    ///
    /// # Errors
    ///
    /// Returns an error if the light does not exist, a setting is invalid, the
    /// file cannot be saved or the loop has stopped.
    pub async fn update_light(&self, id: String, light: LightConfig) -> Result<(), AppError> {
        self.change_devices(move |devices, input_bits, output_bits| {
            let index = find_light(devices, &id)?;
            devices.lights.remove(index);
            light.check(&devices.lights, input_bits, output_bits)?;
            devices.lights.insert(index, light);
            Ok(())
        })
        .await
    }

    /// Deletes a light, saves the change and turns the output off.
    ///
    /// # Errors
    ///
    /// Returns an error if the light does not exist, the file cannot be saved
    /// or the loop has stopped.
    pub async fn delete_light(&self, id: String) -> Result<(), AppError> {
        self.change_devices(move |devices, _, _| {
            let index = find_light(devices, &id)?;
            devices.lights.remove(index);
            Ok(())
        })
        .await
    }

    /// Returns the current contents of the device file.
    pub fn device_file(&self) -> String {
        self.state.borrow().devices.to_toml_string()
    }

    /// Replaces all devices with those from a device file, saves and applies
    /// them.
    ///
    /// Outputs that no device uses anymore are turned off. Other outputs keep
    /// their state.
    ///
    /// # Errors
    ///
    /// Returns an error if the text is not a valid device file, a setting is
    /// invalid, the file cannot be saved or the loop has stopped.
    pub async fn replace_device_file(&self, contents: &str) -> Result<(), AppError> {
        let replacement = DevicesConfig::parse(contents, &self.rail).map_err(|err| {
            err.downcast()
                .map_or_else(AppError::InvalidDeviceFile, AppError::InvalidSetting)
        })?;
        self.change_devices(move |devices, _, _| {
            *devices = replacement;
            Ok(())
        })
        .await
    }

    /// Changes a copy of the devices, saves it and passes it to the loop.
    ///
    /// The change receives the devices and the numbers of inputs and outputs.
    /// Returns after the new devices are visible in the state.
    async fn change_devices<F>(&self, change: F) -> Result<(), AppError>
    where
        F: FnOnce(&mut DevicesConfig, usize, usize) -> Result<(), AppError> + Send + 'static,
    {
        let app = self.clone();
        let runtime = Handle::current();
        // Saving blocks the thread. The task also finishes after the client
        // disconnects, so the file and the loop get the same devices.
        spawn_blocking(move || {
            let file = app.devices_file.blocking_lock();
            let state = app.state.borrow().clone();
            let mut devices = DevicesConfig::clone(&state.devices);
            change(&mut devices, state.inputs.len(), state.outputs.len())?;
            devices
                .save(&file)
                .inspect_err(|err| error!(error = format!("{err:#}"), "Failed to save devices"))
                .map_err(AppError::Save)?;

            let devices = Arc::new(devices);
            app.send(Command::ReplaceDevices(Devices::new(devices.clone())))?;
            // The next change starts from this state, so keep the lock.
            let mut state = app.state.clone();
            runtime
                .block_on(state.wait_for(|state| Arc::ptr_eq(&state.devices, &devices)))
                .map_err(|_| AppError::Stopped)?;
            Ok(())
        })
        .await
        .map_err(|_| AppError::Stopped)?
    }

    fn send(&self, command: Command) -> Result<(), AppError> {
        self.commands.send(command).map_err(|_| AppError::Stopped)
    }
}
