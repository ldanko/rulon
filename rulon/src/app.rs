//! Application state and operations
//!
//! The API and MCP use the same operations. This module exchanges messages
//! with the K-Bus thread and shares no lock with it.

use std::sync::Arc;

use kbus::ProcessData;
use thiserror::Error;
use tokio::sync::{
    mpsc::{UnboundedReceiver, UnboundedSender},
    watch,
};
use tokio_stream::{Stream, StreamExt, wrappers::WatchStream};

use crate::{
    config::DevicesConfig,
    devices::lights::{self, LightState},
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
    /// The K-Bus loop has ended and the application is about to exit.
    #[error("K-Bus loop has stopped")]
    Stopped,
}

/// Access to the latest state and to the operations of the application.
#[derive(Clone)]
pub struct App {
    /// Latest inputs and requested outputs
    io: watch::Receiver<Arc<Snapshot>>,
    devices: Arc<DevicesConfig>,
    commands: UnboundedSender<Command>,
}

impl App {
    /// Waits for the first bus cycle and then follows the state in a new task.
    ///
    /// Returns `None` if the K-Bus loop ends before the first cycle.
    pub async fn start(
        devices: Arc<DevicesConfig>,
        commands: UnboundedSender<Command>,
        mut snapshots: UnboundedReceiver<Snapshot>,
    ) -> Option<App> {
        let first = snapshots.recv().await?;
        let (io_tx, io) = watch::channel(Arc::new(first));
        tokio::spawn(async move {
            while let Some(snapshot) = snapshots.recv().await {
                io_tx.send_replace(Arc::new(snapshot));
            }
        });
        Some(App {
            io,
            devices,
            commands,
        })
    }

    /// Signals the current state at once and then its changes. A slow receiver
    /// skips intermediate changes.
    pub fn changes(&self) -> impl Stream<Item = ()> + use<> {
        WatchStream::new(self.io.clone()).map(|_| ())
    }

    /// Returns the state of all inputs.
    pub fn inputs(&self) -> ProcessData {
        self.io.borrow().inputs.clone()
    }

    /// Returns the state of an input.
    ///
    /// # Errors
    ///
    /// Returns an error if the input does not exist.
    pub fn input(&self, number: usize) -> Result<bool, AppError> {
        self.io
            .borrow()
            .inputs
            .get(number)
            .as_deref()
            .copied()
            .ok_or(AppError::UnknownInput(number))
    }

    /// Returns the requested state of all outputs.
    pub fn outputs(&self) -> ProcessData {
        self.io.borrow().outputs.clone()
    }

    /// Returns the requested state of an output.
    ///
    /// # Errors
    ///
    /// Returns an error if the output does not exist.
    pub fn output(&self, number: usize) -> Result<bool, AppError> {
        self.io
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
        lights::states(&self.devices.lights, &self.io.borrow().outputs)
    }

    /// Requests to turn a light on or off.
    ///
    /// The new state is visible after the next bus cycle.
    ///
    /// # Errors
    ///
    /// Returns an error if the light does not exist or the loop has stopped.
    pub fn set_light(&self, id: &str, on: bool) -> Result<(), AppError> {
        let light = self
            .devices
            .lights
            .iter()
            .find(|light| light.id == id)
            .ok_or_else(|| AppError::UnknownLight(id.to_owned()))?;
        self.send(Command::SetLight {
            output: light.output,
            on,
        })
    }

    fn send(&self, command: Command) -> Result<(), AppError> {
        self.commands.send(command).map_err(|_| AppError::Stopped)
    }
}
