use std::fmt;

use crate::{
    KBus, ProcessImage,
    dal::{ApplicationDeviceInterface, ApplicationState, DeviceId},
    error::{Error, Result},
    kbus::Backend,
    kbus_info::KBusInfo,
};

/// A writer handle for process data.
///
/// Dropping the handle ends the write session. The bus exchanges data on
/// the next cycle. Drop cannot report a failure to end the session.
#[derive(Debug)]
pub struct Writer<'a> {
    dev: &'a mut Hardware,
    task_id: u32,
}

impl<'a> Writer<'a> {
    /// Creates a new writer and initiates the write sequence.
    fn new(dev: &'a mut Hardware, task_id: u32) -> Result<Writer<'a>> {
        dev.adi.write_start(dev.id, task_id)?;

        Ok(Writer { dev, task_id })
    }

    /// Write the bit selected by `1 << (bit_offset % 8)` in `data`.
    /// Use [`Self::write_bool`] for a logical value.
    ///
    /// # Errors
    ///
    /// Returns [`Error::DalError`] on failure or [`Error::Unimplemented`]
    /// if the operation is unavailable.
    pub fn write_bit(&mut self, bit_offset: u32, data: &mut u8) -> Result<()> {
        self.dev
            .adi
            .write_bit(self.dev.id, self.task_id, bit_offset, data)
    }

    /// Writes a boolean value at the specified offset.
    ///
    /// # Errors
    ///
    /// Returns [`Error::DalError`] on failure or [`Error::Unimplemented`]
    /// if the operation is unavailable.
    pub fn write_bool(&mut self, bit_offset: u32, value: bool) -> Result<()> {
        self.dev
            .adi
            .write_bool(self.dev.id, self.task_id, bit_offset, value)
    }

    /// Writes a series of bytes starting at the given byte offset.
    ///
    /// # Errors
    ///
    /// Returns [`Error::DalError`] on failure or [`Error::Unimplemented`]
    /// if the operation is unavailable.
    pub fn write_bytes(&mut self, offset: u32, data: &mut [u8]) -> Result<()> {
        self.dev
            .adi
            .write_bytes(self.dev.id, self.task_id, offset, data)
    }
}

impl<'a> Drop for Writer<'a> {
    fn drop(&mut self) {
        let _ = self.dev.adi.write_end(self.dev.id, self.task_id);
    }
}

/// A reader handle for process data.
///
/// Dropping the handle ends the read session without reporting errors.
#[derive(Debug)]
pub struct Reader<'a> {
    dev: &'a mut Hardware,
    task_id: u32,
}

impl<'a> Reader<'a> {
    /// Creates a new reader and initiates the read sequence.
    fn new(dev: &'a mut Hardware, task_id: u32) -> Result<Reader<'a>> {
        dev.adi.read_start(dev.id, task_id)?;

        Ok(Reader { dev, task_id })
    }

    /// Read the bit into the position selected by `1 << (bit_offset % 8)`.
    /// Use [`Self::read_bool`] for a logical value.
    ///
    /// # Errors
    ///
    /// Returns [`Error::DalError`] on failure or [`Error::Unimplemented`]
    /// if the operation is unavailable.
    pub fn read_bit(&mut self, bit_offset: u32, data: &mut u8) -> Result<()> {
        self.dev
            .adi
            .read_bit(self.dev.id, self.task_id, bit_offset, data)
    }

    /// Reads a boolean value from the specified offset.
    ///
    /// # Errors
    ///
    /// Returns [`Error::DalError`] on failure or [`Error::Unimplemented`]
    /// if the operation is unavailable.
    pub fn read_bool(&mut self, bit_offset: u32, value: &mut bool) -> Result<()> {
        self.dev
            .adi
            .read_bool(self.dev.id, self.task_id, bit_offset, value)
    }

    /// Reads a series of bytes starting at the given byte offset.
    ///
    /// # Errors
    ///
    /// Returns [`Error::DalError`] on failure or [`Error::Unimplemented`]
    /// if the operation is unavailable.
    pub fn read_bytes(&mut self, offset: u32, data: &mut [u8]) -> Result<()> {
        self.dev
            .adi
            .read_bytes(self.dev.id, self.task_id, offset, data)
    }
}

impl<'a> Drop for Reader<'a> {
    fn drop(&mut self) {
        let _ = self.dev.adi.read_end(self.dev.id, self.task_id);
    }
}

/// An open K-Bus device. Dropping the handle closes the device.
pub(crate) struct Hardware {
    adi: ApplicationDeviceInterface,
    id: DeviceId,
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
                };
                let rail = KBusInfo::new(&mut hardware)?.read_rail()?;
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
        self.hardware()?
            .adi
            .application_state_changed(ApplicationState::Running)
    }

    /// Sets the application state to "Stopped".
    ///
    /// # Errors
    ///
    /// Returns [`Error::DalError`] on failure or [`Error::Unimplemented`]
    /// if the operation is unavailable.
    pub fn stop(&mut self) -> Result<()> {
        self.hardware()?
            .adi
            .application_state_changed(ApplicationState::Stopped)
    }

    /// Sets the application state to "Unconfigured".
    ///
    /// # Errors
    ///
    /// Returns [`Error::DalError`] on failure or [`Error::Unimplemented`]
    /// if the operation is unavailable.
    pub fn reset(&mut self) -> Result<()> {
        self.hardware()?
            .adi
            .application_state_changed(ApplicationState::Unconfigured)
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

    /// Begin a write session. Dropping the handle ends the session.
    ///
    /// # Errors
    ///
    /// Returns [`Error::DalError`] on failure or [`Error::Unimplemented`]
    /// if the operation is unavailable.
    pub fn writer(&mut self) -> Result<Writer<'_>> {
        // As doc says, task_id is currently unused.
        let task_id = 0;
        Writer::new(self.hardware()?, task_id)
    }

    /// Begin a read session. Dropping the handle ends the session.
    ///
    /// # Errors
    ///
    /// Returns [`Error::DalError`] on failure or [`Error::Unimplemented`]
    /// if the operation is unavailable.
    pub fn reader(&mut self) -> Result<Reader<'_>> {
        // As doc says, task_id is currently unused.
        let task_id = 0;
        Reader::new(self.hardware()?, task_id)
    }
}

impl Hardware {
    pub(crate) fn cycle(&mut self) -> Result<()> {
        self.adi.push()
    }
}

impl Drop for Hardware {
    fn drop(&mut self) {
        let _ = self.adi.close_device(self.id);
    }
}
