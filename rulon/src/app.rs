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
        Mutex,
        mpsc::{UnboundedReceiver, UnboundedSender},
        watch,
    },
    task::spawn_blocking,
};
use tokio_stream::{Stream, StreamExt, wrappers::WatchStream};
use tracing::error;

use crate::{
    config::{DevicesConfig, InvalidSetting, LightConfig},
    devices::{
        Devices,
        lights::{self, LightState},
    },
    kbus::{Command, Snapshot},
};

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
    /// A setting of a device breaks a rule.
    #[error(transparent)]
    InvalidSetting(#[from] InvalidSetting),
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
        tokio::spawn(async move {
            while let Some(snapshot) = snapshots.recv().await {
                state_tx.send_replace(Arc::new(snapshot));
            }
        });
        Some(App {
            rail: Arc::new(rail),
            state,
            devices_file: Arc::new(Mutex::new(devices_file)),
            commands,
        })
    }

    /// Signals the current state at once and then its changes. A slow receiver
    /// skips intermediate changes.
    pub fn changes(&self) -> impl Stream<Item = ()> + use<> {
        WatchStream::new(self.state.clone()).map(|_| ())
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

    /// Returns the state of all lights.
    pub fn lights(&self) -> Vec<LightState> {
        let state = self.state.borrow();
        lights::states(&state.devices.lights, &state.outputs)
    }

    /// Requests to turn a light on or off.
    ///
    /// The new state is visible after the next bus cycle.
    ///
    /// # Errors
    ///
    /// Returns an error if the light does not exist or the loop has stopped.
    pub fn set_light(&self, id: &str, on: bool) -> Result<(), AppError> {
        find_light(&self.state.borrow().devices, id)?;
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
    /// The light keeps its state, unless it moves to another output. The
    /// previous output is then turned off.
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
