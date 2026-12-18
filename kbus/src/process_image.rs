use std::ops::Range;

use bitvec::prelude::{BitBox, BitVec, Lsb0};

use crate::{ImageError, Module, ProcessData, ProcessDataMut, ProcessRegion, Rail};

#[cfg(test)]
mod tests;

// Rail validates the bounds. An empty direction has no meaningful offset.
fn range(region: ProcessRegion) -> Range<usize> {
    if region.size_bits == 0 {
        return 0..0;
    }
    region.offset_bits..region.offset_bits + region.size_bits
}

/// Local input snapshot and desired outputs for a fixed physical layout.
/// Module views borrow the same buffers as absolute accesses.
///
/// The second module starts two bits into the first byte. Its byte zero
/// covers absolute bits 2 through 9 and leaves the first module untouched.
///
/// ```
/// use kbus::{ImageError, Module, ProcessImage, ProcessRegion, Rail};
///
/// let rail = Rail::from_modules([
///     Module {
///         type_code: 0x8202,
///         channel_count: 2,
///         inputs: ProcessRegion::default(),
///         outputs: ProcessRegion::new(0, 2),
///     },
///     Module {
///         type_code: 0x8802,
///         channel_count: 8,
///         inputs: ProcessRegion::default(),
///         outputs: ProcessRegion::new(2, 8),
///     },
/// ])?;
/// let mut image = ProcessImage::new(rail);
/// image.outputs_mut().write_bit(1, true)?;
/// image.module_mut(1)?.outputs_mut().write_bytes(0, &[0x80])?;
/// assert!(image.outputs().read_bit(9)?);
/// assert!(image.module(0)?.outputs().read_bit(1)?);
/// # Ok::<(), ImageError>(())
/// ```
#[derive(Clone, Debug)]
pub struct ProcessImage {
    rail: Rail,
    inputs: BitBox<u8, Lsb0>,
    outputs: BitBox<u8, Lsb0>,
}

impl ProcessImage {
    /// Allocate zeroed local storage without writing to the bus.
    pub fn new(rail: Rail) -> Self {
        Self {
            inputs: BitVec::repeat(false, rail.input_bits()).into_boxed_bitslice(),
            outputs: BitVec::repeat(false, rail.output_bits()).into_boxed_bitslice(),
            rail,
        }
    }

    /// Physical layout used to address this image.
    pub fn rail(&self) -> &Rail {
        &self.rail
    }

    /// Input snapshot, addressed from bit zero of the input image.
    pub fn inputs(&self) -> ProcessData<'_> {
        ProcessData(&self.inputs)
    }

    #[cfg(feature = "simulated")]
    pub(crate) fn inputs_mut(&mut self) -> ProcessDataMut<'_> {
        ProcessDataMut(&mut self.inputs)
    }

    #[cfg(feature = "simulated")]
    pub(crate) fn synchronize(&mut self, device: &mut Self) {
        // Both images are created from the same immutable rail.
        device.outputs.copy_from_bitslice(&self.outputs);
        self.inputs.copy_from_bitslice(&device.inputs);
    }

    /// Desired outputs, without physical feedback.
    pub fn outputs(&self) -> ProcessData<'_> {
        ProcessData(&self.outputs)
    }

    /// Modify desired outputs using absolute addresses.
    pub fn outputs_mut(&mut self) -> ProcessDataMut<'_> {
        ProcessDataMut(&mut self.outputs)
    }

    fn descriptor(&self, index: usize) -> Result<Module, ImageError> {
        self.rail
            .modules()
            .get(index)
            .copied()
            .ok_or(ImageError::NoModule(index))
    }

    /// Borrow both directions by zero-based physical module index.
    ///
    /// # Errors
    ///
    /// Returns [`ImageError::NoModule`] if the index is outside the rail.
    pub fn module(&self, index: usize) -> Result<ModuleView<'_>, ImageError> {
        let module = self.descriptor(index)?;
        Ok(ModuleView {
            inputs: ProcessData(&self.inputs[range(module.inputs)]),
            outputs: ProcessData(&self.outputs[range(module.outputs)]),
        })
    }

    /// Borrow a module by zero-based index with write access only to its outputs.
    ///
    /// # Errors
    ///
    /// Returns [`ImageError::NoModule`] if the index is outside the rail.
    pub fn module_mut(&mut self, index: usize) -> Result<ModuleViewMut<'_>, ImageError> {
        let module = self.descriptor(index)?;
        Ok(ModuleViewMut {
            inputs: ProcessData(&self.inputs[range(module.inputs)]),
            outputs: ProcessDataMut(&mut self.outputs[range(module.outputs)]),
        })
    }
}

/// Module data with addresses relative to each region.
#[derive(Debug)]
pub struct ModuleView<'a> {
    inputs: ProcessData<'a>,
    outputs: ProcessData<'a>,
}

impl<'a> ModuleView<'a> {
    /// Input region, possibly empty.
    pub fn inputs(&self) -> ProcessData<'a> {
        self.inputs
    }

    /// Desired output region, possibly empty.
    pub fn outputs(&self) -> ProcessData<'a> {
        self.outputs
    }
}

/// Module view with exclusive access to its outputs.
#[derive(Debug)]
pub struct ModuleViewMut<'a> {
    inputs: ProcessData<'a>,
    outputs: ProcessDataMut<'a>,
}

impl<'a> ModuleViewMut<'a> {
    /// Input region, possibly empty.
    pub fn inputs(&self) -> ProcessData<'a> {
        self.inputs
    }

    /// Desired output region, possibly empty.
    pub fn outputs(&self) -> ProcessData<'_> {
        self.outputs.as_read_only()
    }

    /// Modify this module's desired outputs.
    pub fn outputs_mut(&mut self) -> ProcessDataMut<'_> {
        ProcessDataMut(self.outputs.0)
    }
}
