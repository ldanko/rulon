#[cfg(feature = "hardware")]
use std::ffi::NulError;
use std::result;

#[cfg(feature = "hardware")]
use kbus_sys as ffi;
use thiserror::Error;

use crate::ProcessRegion;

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
}

#[cfg(feature = "hardware")]
/// An enumeration of the possible result codes returned by DAL functions.
#[repr(i32)]
pub enum DalResult {
    Success = ffi::DAL_SUCCESS.cast_signed(),
    Failure = ffi::DAL_FAILURE,
    NotUsed = ffi::DAL_NOTUSED.cast_signed(),
}

#[cfg(feature = "hardware")]
impl From<i32> for DalResult {
    fn from(value: i32) -> DalResult {
        match value {
            -1 => DalResult::Failure,
            0 => DalResult::Success,
            1 => DalResult::NotUsed,
            v => {
                eprintln!("unexpected DAL result value: {v}");
                DalResult::Failure
            }
        }
    }
}

#[cfg(feature = "hardware")]
impl DalResult {
    pub(super) fn into_result(self) -> Result<()> {
        match self {
            Self::Success => Ok(()),
            Self::Failure => Err(Error::DalError),
            Self::NotUsed => Err(Error::Unimplemented),
        }
    }
}

/// Errors reported by K-Bus operations.
#[derive(Debug, Error)]
pub enum Error {
    /// An invalid module layout or process image address.
    #[error(transparent)]
    Image(#[from] ImageError),
    /// A WAGO information request failed during discovery.
    #[cfg(feature = "hardware")]
    #[error("K-Bus information request {operation} failed with status {status}")]
    Discovery {
        /// Name of the failed WAGO operation.
        operation: &'static str,
        /// Native return code.
        status: i32,
    },
    /// The bus reported a fault during discovery.
    #[cfg(any(feature = "hardware", test))]
    #[error("K-Bus fault {code} at position {position} (argument {argument})")]
    BusFault {
        /// WAGO error code.
        code: u16,
        /// Error-specific argument.
        argument: u16,
        /// Position reported by WAGO.
        position: u16,
    },
    /// Discovery returned inconsistent or out-of-range module counts.
    #[cfg(any(feature = "hardware", test))]
    #[error("expected {expected} K-Bus modules, got {actual} from {source_name}")]
    ModuleCount {
        /// Module count or maximum capacity.
        expected: usize,
        /// Count reported by the provider.
        actual: usize,
        /// Source of the unexpected count.
        source_name: &'static str,
    },
    /// A panic interrupted device access. Create a fresh simulation.
    #[cfg(feature = "simulated")]
    #[error("simulated K-Bus state is poisoned")]
    Poisoned,
    /// The function is not implemented by the device.
    #[cfg(feature = "hardware")]
    #[error("function is not implemented by the device")]
    Unimplemented,
    /// A DAL operation failed.
    #[cfg(feature = "hardware")]
    #[error("DAL operation failed")]
    DalError,
    /// An interior nul byte was found in a string.
    #[cfg(feature = "hardware")]
    #[error("interior nul byte found")]
    NulError,
    /// The specified device was not found.
    #[cfg(feature = "hardware")]
    #[error("device not found")]
    DeviceNotFound,
}

#[cfg(feature = "hardware")]
impl From<NulError> for Error {
    fn from(_: NulError) -> Error {
        Error::NulError
    }
}

/// A convenient type alias for results returned by the kbus library.
pub type Result<T> = result::Result<T, Error>;
