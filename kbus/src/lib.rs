//! # kbus Library
//!
//! The **kbus** crate provides a high-level Rust API for interfacing with the K-Bus on
//! WAGO devices. The hardware build uses the WAGO Device Abstraction Layer
//! (DAL) via `kbus-sys`. Host builds use the in-memory `kbus-mock` implementation.
//!
//! The main entry point to interact with the bus is the [`KBus`] type. For error handling,
//! refer to the [`Error`] type.
//!
//! [`ProcessImage`] provides local, bounds-checked access to a [`Rail`]'s
//! process data independently of the selected bus implementation.
#[cfg(kbus_hardware)]
use kbus_sys as ffi;

#[cfg(kbus_hardware)]
mod dal;
#[cfg(kbus_hardware)]
mod error;
#[cfg(kbus_hardware)]
mod kbus;
mod module;
mod process_data;
mod process_image;
mod rail;

#[cfg(kbus_hardware)]
pub use error::Error;
#[cfg(kbus_hardware)]
pub use kbus::KBus;
#[cfg(not(kbus_hardware))]
pub use kbus_mock::{Error, KBus, get_output_bit, reset_state, set_input_bit};
pub use module::{Module, ProcessRegion};
pub use process_data::{ImageError, ProcessData, ProcessDataMut};
pub use process_image::{ModuleView, ModuleViewMut, ProcessImage};
pub use rail::Rail;
