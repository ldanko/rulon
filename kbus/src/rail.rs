use crate::{ImageError, Module, ProcessDataView, ProcessRegion};

/// Validated module layout. Input and output addresses are independent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rail {
    modules: Box<[Module]>,
    input_bits: usize,
    output_bits: usize,
}

impl Rail {
    /// Preserve physical order and reported offsets, including alignment gaps.
    /// Empty regions contribute no bits, regardless of their offset.
    ///
    /// # Errors
    ///
    /// - [`ImageError::InvalidRegion`] if a region end cannot be represented.
    /// - [`ImageError::Overlap`] if modules share bits in the same direction.
    pub fn from_modules(modules: impl Into<Box<[Module]>>) -> Result<Self, ImageError> {
        let modules = modules.into();
        let input_bits = extent(&modules, |m| m.inputs)?;
        let output_bits = extent(&modules, |m| m.outputs)?;
        Ok(Self {
            modules,
            input_bits,
            output_bits,
        })
    }

    /// Modules in physical order, indexed from zero.
    pub fn modules(&self) -> &[Module] {
        &self.modules
    }

    /// Span through the last input bit, including any gaps.
    pub fn input_bits(&self) -> usize {
        self.input_bits
    }

    /// Span through the last output bit, including any gaps.
    pub fn output_bits(&self) -> usize {
        self.output_bits
    }
}

fn extent(modules: &[Module], region: fn(&Module) -> ProcessRegion) -> Result<usize, ImageError> {
    let mut regions = Vec::with_capacity(modules.len());
    regions.extend(modules.iter().map(region).filter(|r| r.size_bits != 0));
    regions.sort_unstable_by_key(|r| r.offset_bits);
    let mut end = 0;
    for r in regions {
        if r.offset_bits < end {
            return Err(ImageError::Overlap(r.offset_bits));
        }
        end = r
            .offset_bits
            .checked_add(r.size_bits)
            .filter(|&n| n <= ProcessDataView::MAX_BITS)
            .ok_or(ImageError::InvalidRegion(r))?;
    }
    Ok(end)
}
