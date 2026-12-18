use std::ops::Range;

use bitvec::prelude::{BitBox, BitSlice, BitVec, Lsb0};
#[cfg(any(feature = "hardware", test))]
use bitvec::view::BitView;

use crate::{ImageError, Module, ProcessRegion, Rail};

#[cfg(test)]
mod tests;

/// Owned input or output bits in least-significant-bit-first order.
/// The length is fixed at creation. Borrows as [`ProcessDataView`].
pub type ProcessData = BitBox<u8, Lsb0>;

/// View of process image or module bits, like `str` for `String`.
/// Use `&ProcessDataView` for reads or `&mut ProcessDataView` for writes.
/// [`ProcessData::from_bitslice`] makes an owned copy.
pub type ProcessDataView = BitSlice<u8, Lsb0>;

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
/// The second module starts two bits into the first byte. Its output slice
/// covers absolute bits 2 through 9 and leaves the first module untouched.
///
/// ```
/// use kbus::{ImageError, Module, ProcessImage, ProcessRegion, Rail};
///
/// let rail = Rail::from_modules([
///     Module {
///         type_code: 0x8202,
///         inputs: ProcessRegion::default(),
///         outputs: ProcessRegion::new(0, 2),
///     },
///     Module {
///         type_code: 0x8802,
///         inputs: ProcessRegion::default(),
///         outputs: ProcessRegion::new(2, 8),
///     },
/// ])?;
/// let mut image = ProcessImage::new(rail);
/// image.outputs_mut().set(1, true);
/// image.module_mut(1)?.outputs_mut().set(7, true);
/// assert!(image.outputs()[9]);
/// assert!(image.module(0)?.outputs()[1]);
/// # Ok::<(), ImageError>(())
/// ```
#[derive(Clone, Debug)]
pub struct ProcessImage {
    rail: Rail,
    inputs: ProcessData,
    outputs: ProcessData,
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
    pub fn inputs(&self) -> &ProcessDataView {
        &self.inputs
    }

    #[cfg(feature = "simulated")]
    pub(crate) fn inputs_mut(&mut self) -> &mut ProcessDataView {
        &mut self.inputs
    }

    #[cfg(feature = "simulated")]
    pub(crate) fn synchronize(&mut self, device: &mut Self) {
        // Both images are created from the same immutable rail.
        device.outputs.copy_from_bitslice(&self.outputs);
        self.inputs.copy_from_bitslice(&device.inputs);
    }

    #[cfg(any(feature = "hardware", test))]
    pub(crate) fn output_bytes(&self) -> &[u8] {
        // Only logical bits can be modified. Padding stays zero from allocation.
        self.outputs.as_raw_slice()
    }

    #[cfg(any(feature = "hardware", test))]
    pub(crate) fn publish_inputs(&mut self, data: &[u8]) {
        // The cycle buffer and image share the same immutable layout.
        let bits = self.inputs.len();
        self.inputs
            .copy_from_bitslice(&data.view_bits::<Lsb0>()[..bits]);
    }

    /// Desired outputs, without physical feedback.
    pub fn outputs(&self) -> &ProcessDataView {
        &self.outputs
    }

    /// Modify desired outputs using absolute addresses.
    pub fn outputs_mut(&mut self) -> &mut ProcessDataView {
        &mut self.outputs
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
            inputs: &self.inputs[range(module.inputs)],
            outputs: &self.outputs[range(module.outputs)],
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
            inputs: &self.inputs[range(module.inputs)],
            outputs: &mut self.outputs[range(module.outputs)],
        })
    }
}

/// Module data with addresses relative to each region.
#[derive(Debug)]
pub struct ModuleView<'a> {
    inputs: &'a ProcessDataView,
    outputs: &'a ProcessDataView,
}

impl<'a> ModuleView<'a> {
    /// Input region, possibly empty.
    pub fn inputs(&self) -> &'a ProcessDataView {
        self.inputs
    }

    /// Desired output region, possibly empty.
    pub fn outputs(&self) -> &'a ProcessDataView {
        self.outputs
    }
}

/// Module view with exclusive access to its outputs.
#[derive(Debug)]
pub struct ModuleViewMut<'a> {
    inputs: &'a ProcessDataView,
    outputs: &'a mut ProcessDataView,
}

impl<'a> ModuleViewMut<'a> {
    /// Input region, possibly empty.
    pub fn inputs(&self) -> &'a ProcessDataView {
        self.inputs
    }

    /// Desired output region, possibly empty.
    pub fn outputs(&self) -> &ProcessDataView {
        self.outputs
    }

    /// Modify this module's desired outputs.
    pub fn outputs_mut(&mut self) -> &mut ProcessDataView {
        self.outputs
    }
}
