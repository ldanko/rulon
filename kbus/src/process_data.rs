use std::ops::Range;

use bitvec::{
    prelude::{BitSlice, Lsb0},
    view::BitView,
};
use thiserror::Error;

use crate::ProcessRegion;

pub(crate) type Bits = BitSlice<u8, Lsb0>;

/// Layout and local data errors shared by both backends.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum ImageError {
    /// The region exceeds the representable image size.
    #[error("invalid process region {0:?}")]
    InvalidRegion(ProcessRegion),
    /// Two modules claim the same bits in one direction.
    #[error("overlapping module regions at bit {0}")]
    Overlap(usize),
    /// The zero-based module index is outside the rail.
    #[error("no module at index {0}")]
    NoModule(usize),
    /// A bit outside the view was requested.
    #[error("bit {offset} outside a {bits}-bit view")]
    BitRange {
        /// Requested bit offset relative to the view.
        offset: usize,
        /// Available bits in the view.
        bits: usize,
    },
    /// The requested bytes do not fit entirely within this view.
    #[error("{len} bytes at byte offset {offset} outside a {bits}-bit view")]
    ByteRange {
        /// Requested byte offset relative to the view.
        offset: usize,
        /// Number of bytes requested.
        len: usize,
        /// Available bits, including the final partial byte.
        bits: usize,
    },
}

fn byte_range(bits: usize, offset: usize, len: usize) -> Result<Range<usize>, ImageError> {
    let bytes = bits / 8;
    if offset > bytes || len > bytes - offset {
        return Err(ImageError::ByteRange { offset, len, bits });
    }
    Ok(offset * 8..(offset + len) * 8)
}

/// A read-only view with zero-based addresses relative to its first bit.
#[derive(Clone, Copy, Debug)]
pub struct ProcessData<'a>(pub(crate) &'a Bits);

impl ProcessData<'_> {
    /// Number of bits, including any partial last byte.
    pub fn len_bits(&self) -> usize {
        self.0.len()
    }

    /// Read one bit as a logical value.
    ///
    /// # Errors
    ///
    /// Returns [`ImageError::BitRange`] if the bit lies outside the view.
    pub fn read_bit(&self, offset: usize) -> Result<bool, ImageError> {
        self.0
            .get(offset)
            .map(|bit| *bit)
            .ok_or(ImageError::BitRange {
                offset,
                bits: self.len_bits(),
            })
    }

    /// Read complete bytes at a relative byte offset, least significant bit first.
    /// An invalid range leaves the destination unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`ImageError::ByteRange`] if the offset or length exceeds
    /// the complete bytes in the view. Use bit access for a partial byte.
    pub fn read_bytes(&self, offset: usize, data: &mut [u8]) -> Result<(), ImageError> {
        let range = byte_range(self.len_bits(), offset, data.len())?;
        data.view_bits_mut::<Lsb0>()
            .copy_from_bitslice(&self.0[range]);
        Ok(())
    }
}

/// Exclusive view of desired outputs. Writes only change local data.
#[derive(Debug)]
pub struct ProcessDataMut<'a>(pub(crate) &'a mut Bits);

impl ProcessDataMut<'_> {
    /// Borrow the contents without releasing the exclusive view.
    pub fn as_read_only(&self) -> ProcessData<'_> {
        ProcessData(self.0)
    }

    /// Set one bit at a relative bit offset.
    ///
    /// # Errors
    ///
    /// Returns [`ImageError::BitRange`] if the bit lies outside the view.
    pub fn write_bit(&mut self, offset: usize, value: bool) -> Result<(), ImageError> {
        let bits = self.0.len();
        let mut bit = self
            .0
            .get_mut(offset)
            .ok_or(ImageError::BitRange { offset, bits })?;
        *bit = value;
        Ok(())
    }

    /// Write complete bytes at a relative byte offset, least significant bit first.
    /// An invalid range leaves all outputs unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`ImageError::ByteRange`] if the offset or length exceeds
    /// the complete bytes in the view. Use bit access for a partial byte.
    pub fn write_bytes(&mut self, offset: usize, data: &[u8]) -> Result<(), ImageError> {
        let range = byte_range(self.0.len(), offset, data.len())?;
        self.0[range].copy_from_bitslice(data.view_bits::<Lsb0>());
        Ok(())
    }
}
