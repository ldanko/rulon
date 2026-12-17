use std::fmt;

/// A bit range in one direction of the process image.
/// A zero length means that the module has no data in this direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProcessRegion {
    /// Absolute bit offset reported by the bus.
    pub offset_bits: usize,
    /// Number of data bits, excluding any padding between modules.
    pub size_bits: usize,
}

impl ProcessRegion {
    /// Describe a region. [`crate::Rail::from_modules`] validates the complete layout.
    pub const fn new(offset_bits: usize, size_bits: usize) -> Self {
        Self {
            offset_bits,
            size_bits,
        }
    }
}

/// Physical module metadata in bus order, without application identity.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Module {
    /// Terminal type code reported by the bus.
    pub type_code: u16,
    /// Reported channel count, independent of process data width.
    pub channel_count: u8,
    /// Region in the input image.
    pub inputs: ProcessRegion,
    /// Region in the output image.
    pub outputs: ProcessRegion,
}

impl fmt::Debug for Module {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Module")
            .field("type_code", &format_args!("{:#06X}", self.type_code))
            .field("channel_count", &self.channel_count)
            .field("inputs", &self.inputs)
            .field("outputs", &self.outputs)
            .finish()
    }
}
