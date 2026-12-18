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

/// A single bus and its local process image. Dropping a hardware bus closes it.
///
/// The simulator uses the supplied rail. Hardware still uses direct DAL
/// reader and writer sessions and exposes an empty local image.
#[derive(Debug)]
pub struct KBus {
    pub(crate) image: ProcessImage,
    pub(crate) backend: Backend,
}

impl KBus {
    /// Local image layout. Empty for direct DAL sessions.
    pub fn rail(&self) -> &Rail {
        self.image.rail()
    }

    /// Inputs sampled at the last cycle, addressed from bit zero.
    pub fn inputs(&self) -> ProcessData<'_> {
        self.image.inputs()
    }

    /// Local output requests, including changes pending the next cycle.
    pub fn outputs(&self) -> ProcessData<'_> {
        self.image.outputs()
    }

    /// Stage output changes for the next cycle.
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

    /// Exchange outputs and sample inputs for one cycle.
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
