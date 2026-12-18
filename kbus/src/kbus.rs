#[cfg(feature = "hardware")]
use crate::hardware::Hardware;
#[cfg(feature = "simulated")]
use crate::simulation::Simulation;
use crate::{
    ImageError, ModuleView, ModuleViewMut, ProcessDataView, ProcessImage, Rail,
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
/// discovers the modules in physical order. Each open starts with zeroed
/// inputs and outputs. Stage outputs with [`Self::outputs_mut`] and call
/// [`Self::trigger_bus_cycle`] to exchange data. Dropping the handle
/// closes the device.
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

    /// Local input image, addressed from bit zero.
    pub fn inputs(&self) -> &ProcessDataView {
        self.image.inputs()
    }

    /// Local output requests. These do not confirm physical actuation.
    pub fn outputs(&self) -> &ProcessDataView {
        self.image.outputs()
    }

    /// Modify the local output image. Changes take effect on the next cycle.
    pub fn outputs_mut(&mut self) -> &mut ProcessDataView {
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

    /// Exchange desired outputs and sample inputs once.
    ///
    /// Hardware writes the entire output image on the first cycle, after
    /// application state changes and whenever the desired bytes change.
    /// Push and input sampling run even with unchanged outputs.
    ///
    /// # Errors
    ///
    /// Hardware returns `Error::DalError` on failure or `Error::Unimplemented`
    /// if a required operation is unavailable.
    /// Write or Push failure forces a full write on the next explicit cycle.
    /// A read failure leaves outputs transferred. All failures preserve the
    /// last complete input sample. The caller decides whether to continue.
    /// Simulation reports a poisoned controller lock.
    pub fn trigger_bus_cycle(&mut self) -> BusResult<()> {
        match &mut self.backend {
            #[cfg(feature = "hardware")]
            Backend::Hardware(device) => device.cycle(&mut self.image),
            #[cfg(feature = "simulated")]
            Backend::Simulated(simulation) => simulation.cycle(&mut self.image),
        }
    }
}
