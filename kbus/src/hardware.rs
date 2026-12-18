use std::fmt;

use crate::{
    KBus, ProcessImage,
    dal::{ApplicationDeviceInterface, ApplicationState, DeviceId},
    error::{Error, Result},
    kbus::Backend,
    kbus_info::KBusInfo,
};

/// An open K-Bus device. Dropping the handle closes the device.
pub(crate) struct Hardware {
    adi: ApplicationDeviceInterface,
    id: DeviceId,
    inputs: Box<[u8]>,
    outputs: Box<[u8]>,
    confirmed: bool,
}

impl fmt::Debug for Hardware {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Hardware")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl KBus {
    fn hardware(&mut self) -> Result<&mut Hardware> {
        match &mut self.backend {
            Backend::Hardware(device) => Ok(device),
            #[cfg(feature = "simulated")]
            Backend::Simulated(_) => Err(Error::Unimplemented),
        }
    }

    /// Open `libpackbus` and discover the current rail using WAGO's default layout.
    /// This does not change application state or write the local image to the bus.
    ///
    /// # Errors
    ///
    /// - [`Error::DeviceNotFound`] if the bus is absent.
    /// - [`Error::DalError`] if initialization, discovery or opening fails.
    /// - [`Error::Unimplemented`] if the provider lacks a required operation.
    /// - [`Error::Discovery`] or [`Error::BusFault`] if metadata cannot be read.
    /// - [`Error::ModuleCount`] or [`Error::Image`] for an inconsistent layout.
    pub fn new() -> Result<KBus> {
        let mut adi = ApplicationDeviceInterface::new()?;
        for device in adi.get_device_list()? {
            if device.name() == "libpackbus" {
                adi.open_device(device.id())?;
                // Own the open device before discovery so errors close it as well.
                let mut hardware = Hardware {
                    adi,
                    id: device.id(),
                    inputs: Box::default(),
                    outputs: Box::default(),
                    confirmed: false,
                };
                let rail = KBusInfo::new(&mut hardware)?.read_rail()?;
                hardware.inputs = vec![0; rail.input_bits().div_ceil(8)].into_boxed_slice();
                hardware.outputs = vec![0; rail.output_bits().div_ceil(8)].into_boxed_slice();
                return Ok(KBus {
                    backend: Backend::Hardware(hardware),
                    image: ProcessImage::new(rail),
                });
            }
        }
        Err(Error::DeviceNotFound)
    }

    /// Sets the application state to "Running".
    ///
    /// # Errors
    ///
    /// Returns [`Error::DalError`] on failure or [`Error::Unimplemented`]
    /// if the operation is unavailable.
    pub fn start(&mut self) -> Result<()> {
        self.hardware()?.change_state(ApplicationState::Running)
    }

    /// Sets the application state to "Stopped".
    ///
    /// # Errors
    ///
    /// Returns [`Error::DalError`] on failure or [`Error::Unimplemented`]
    /// if the operation is unavailable.
    pub fn stop(&mut self) -> Result<()> {
        self.hardware()?.change_state(ApplicationState::Stopped)
    }

    /// Sets the application state to "Unconfigured".
    ///
    /// # Errors
    ///
    /// Returns [`Error::DalError`] on failure or [`Error::Unimplemented`]
    /// if the operation is unavailable.
    pub fn reset(&mut self) -> Result<()> {
        self.hardware()?
            .change_state(ApplicationState::Unconfigured)
    }

    /// Retrieves the sizes of the device's input and output areas.
    ///
    /// On FW32 both values can be 12000 even on a smaller installation.
    /// Do not use them as the number of connected channels.
    ///
    /// # Errors
    ///
    /// Returns [`Error::DalError`] on failure or [`Error::Unimplemented`]
    /// if the operation is unavailable.
    pub fn io_sizes(&mut self) -> Result<(u32, u32)> {
        let device = self.hardware()?;
        device.adi.get_io_sizes(device.id)
    }
}

impl Hardware {
    fn change_state(&mut self, state: ApplicationState) -> Result<()> {
        self.confirmed = false;
        self.adi.application_state_changed(state)
    }

    pub(crate) fn cycle(&mut self, image: &mut ProcessImage) -> Result<()> {
        let desired = image.output_bytes();
        let write = !desired.is_empty() && (!self.confirmed || desired != &*self.outputs);

        // A failed Push leaves the outputs unknown even if no write was needed.
        self.confirmed = false;
        if write {
            self.outputs.copy_from_slice(desired);
            self.adi.write_start(self.id, 0)?;
            // Always end an open session and report the first failure.
            let result = self.adi.write_bytes(self.id, 0, 0, &mut self.outputs);
            let end = self.adi.write_end(self.id, 0);
            result.and(end)?;
        }

        self.adi.push()?;
        self.confirmed = true;

        if !self.inputs.is_empty() {
            self.inputs.fill(0);
            self.adi.read_start(self.id, 0)?;
            let result = self.adi.read_bytes(self.id, 0, 0, &mut self.inputs);
            let end = self.adi.read_end(self.id, 0);
            result.and(end)?;
            image.publish_inputs(&self.inputs);
        }
        Ok(())
    }
}

impl Drop for Hardware {
    fn drop(&mut self) {
        let _ = self.adi.close_device(self.id);
    }
}
