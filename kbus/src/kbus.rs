#[cfg(feature = "hardware")]
use crate::hardware::Hardware;
#[cfg(feature = "simulated")]
use crate::simulation::Simulation;
use crate::{
    ImageError, ModuleView, ModuleViewMut, ProcessData, ProcessDataMut, ProcessImage, Rail,
    error::Result as BusResult,
};

#[derive(Debug)]
pub(crate) enum Backend {
    #[cfg(feature = "hardware")]
    Hardware(Hardware),
    #[cfg(feature = "simulated")]
    Simulated(Simulation),
}

/// A handle to the WAGO K-Bus and its local process image.
///
/// With the default `hardware` feature, `KBus::new()` opens the device and
/// discovers the modules in physical order. Use `writer()` to prepare outputs,
/// [`Self::trigger_bus_cycle`] to exchange data and `reader()` to read inputs.
/// Hardware cycles do not yet synchronize the local image. Dropping the
/// handle closes the device.
///
/// The optional `simulated` feature provides `KBus::simulated(rail)` for
/// testing. Each simulated cycle synchronizes the local image with the
/// controller.
#[derive(Debug)]
pub struct KBus {
    pub(crate) image: ProcessImage,
    pub(crate) backend: Backend,
}

impl KBus {
    /// Physical layout discovered on open or supplied to the simulator.
    pub fn rail(&self) -> &Rail {
        self.image.rail()
    }

    /// Local input image, addressed from bit zero. Use `reader()` on hardware.
    pub fn inputs(&self) -> ProcessData<'_> {
        self.image.inputs()
    }

    /// Local output requests. Hardware writes through `writer()` bypass this image.
    pub fn outputs(&self) -> ProcessData<'_> {
        self.image.outputs()
    }

    /// Modify the local output image. Use `writer()` for physical outputs.
    pub fn outputs_mut(&mut self) -> ProcessDataMut<'_> {
        self.image.outputs_mut()
    }

    /// Borrow the local image of a module in physical order.
    ///
    /// # Errors
    ///
    /// Returns [`ImageError::NoModule`] for an unknown zero-based index.
    pub fn module(&self, index: usize) -> Result<ModuleView<'_>, ImageError> {
        self.image.module(index)
    }

    /// Borrow a module with write access to its desired outputs.
    ///
    /// # Errors
    ///
    /// Returns [`ImageError::NoModule`] for an unknown zero-based index.
    pub fn module_mut(&mut self, index: usize) -> Result<ModuleViewMut<'_>, ImageError> {
        self.image.module_mut(index)
    }

    /// Run one bus cycle. On hardware, DAL exchanges the prepared outputs
    /// and samples inputs for the next read session.
    /// In simulation, only the last write to each output is transferred.
    ///
    /// # Errors
    ///
    /// Returns a device error on DAL failure or a poisoned simulation lock.
    pub fn trigger_bus_cycle(&mut self) -> BusResult<()> {
        match &mut self.backend {
            #[cfg(feature = "hardware")]
            Backend::Hardware(device) => device.cycle(),
            #[cfg(feature = "simulated")]
            Backend::Simulated(simulation) => simulation.cycle(&mut self.image),
        }
    }
}
