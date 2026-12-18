//! # kbus Library
//!
//! The **kbus** crate provides a high-level Rust API for interfacing with the K-Bus on
//! WAGO devices. The hardware build uses the WAGO Device Abstraction Layer
//! (DAL) via `kbus-sys`. Enable `simulated` for an independent in-memory bus.
//!
//! The main entry point to interact with the bus is the [`KBus`] type. For error handling,
//! refer to the [`Error`] type.
//!
//! [`ProcessImage`] provides local, bounds-checked access to a [`Rail`]'s
//! process data independently of the selected bus implementation.

#[cfg(not(any(feature = "hardware", feature = "simulated")))]
compile_error!("Enable at least one K-Bus feature: hardware or simulated");

#[cfg(feature = "hardware")]
mod dal;
mod error;
#[cfg(feature = "hardware")]
mod hardware;
#[cfg(any(feature = "hardware", feature = "simulated"))]
mod kbus;
mod module;
mod process_data;
mod process_image;
mod rail;
#[cfg(feature = "simulated")]
mod simulation;

pub use error::Error;
#[cfg(any(feature = "hardware", feature = "simulated"))]
pub use kbus::KBus;
pub use module::{Module, ProcessRegion};
pub use process_data::{ImageError, ProcessData, ProcessDataMut};
pub use process_image::{ModuleView, ModuleViewMut, ProcessImage};
pub use rail::Rail;
#[cfg(feature = "simulated")]
pub use simulation::Controller;
