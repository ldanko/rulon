use std::{
    fmt,
    sync::{Arc, Mutex, MutexGuard},
};

use crate::{Error, ImageError, KBus, ProcessImage, Rail, kbus::Backend};

#[cfg(test)]
mod tests;

type Observer = Box<dyn FnMut(&ProcessImage) + Send>;

pub(crate) struct Simulation {
    controller: Controller,
    observer: Option<Observer>,
}

impl fmt::Debug for Simulation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Simulation")
            .field("has_observer", &self.observer.is_some())
            .finish_non_exhaustive()
    }
}

impl Simulation {
    pub(crate) fn cycle(&mut self, image: &mut ProcessImage) -> Result<(), Error> {
        {
            let mut device = self.controller.lock()?;
            image.synchronize(&mut device);
        }
        if let Some(observer) = &mut self.observer {
            observer(image);
        }
        Ok(())
    }
}

impl KBus {
    /// Create an isolated bus and controller with zeroed inputs and outputs.
    /// Dropping the controller leaves the bus running with the last input values.
    pub fn simulated(rail: Rail) -> (Self, Controller) {
        let image = ProcessImage::new(rail);
        let controller = Controller(Arc::new(Mutex::new(image.clone())));
        let backend = Backend::Simulated(Simulation {
            controller: controller.clone(),
            observer: None,
        });
        (Self { image, backend }, controller)
    }

    /// Replace the observer called once after each successful simulated cycle.
    /// It borrows the synchronized local image after the device lock is released.
    /// The next cycle must wait for the callback to return.
    ///
    /// # Errors
    ///
    /// Returns an unsupported operation error when called on a hardware bus.
    pub fn on_cycle(
        &mut self,
        observer: impl FnMut(&ProcessImage) + Send + 'static,
    ) -> Result<(), Error> {
        match &mut self.backend {
            Backend::Simulated(simulation) => {
                simulation.observer = Some(Box::new(observer));
                Ok(())
            }
            #[cfg(feature = "hardware")]
            Backend::Hardware(_) => Err(Error::Unimplemented),
        }
    }
}

/// Device side of one simulation. Clones control the same device from any thread.
#[derive(Clone, Debug)]
pub struct Controller(Arc<Mutex<ProcessImage>>);

impl Controller {
    fn lock(&self) -> Result<MutexGuard<'_, ProcessImage>, Error> {
        self.0.lock().map_err(|_| Error::Poisoned)
    }

    /// Set an absolute input bit for the next cycle.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Image`] for an invalid offset or [`Error::Poisoned`]
    /// if the device lock was poisoned.
    pub fn set_input_bit(&self, offset: usize, value: bool) -> Result<(), Error> {
        let mut device = self.lock()?;
        let inputs = device.inputs_mut();
        let bits = inputs.len();
        *inputs
            .get_mut(offset)
            .ok_or(ImageError::BitRange { offset, bits })? = value;
        Ok(())
    }

    /// Read an absolute output bit transferred in the last cycle.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Image`] for an invalid offset or [`Error::Poisoned`]
    /// if the device lock was poisoned.
    pub fn get_output_bit(&self, offset: usize) -> Result<bool, Error> {
        let device = self.lock()?;
        let outputs = device.outputs();
        Ok(*outputs.get(offset).ok_or(ImageError::BitRange {
            offset,
            bits: outputs.len(),
        })?)
    }
}
