//! # WAGO K-Bus
//!
//! [`KBus`] discovers connected modules, reads inputs, writes outputs and
//! drives bus cycles on WAGO controllers. The default `hardware` feature
//! uses the WAGO Device Abstraction Layer (DAL) through `kbus-sys`.
//!
//! [`Rail`] describes the module layout. [`ProcessImage`] provides local,
//! bounds-checked access to its bit ranges. Bus operations report [`Error`].
//!
//! For tests without a controller, enable the optional `simulated` feature.

#[cfg(not(any(feature = "hardware", feature = "simulated")))]
compile_error!("Enable at least one K-Bus feature: hardware or simulated");

#[cfg(feature = "hardware")]
mod dal;
mod error;
#[cfg(feature = "hardware")]
mod hardware;
#[cfg(any(feature = "hardware", feature = "simulated"))]
mod kbus;
#[cfg(any(feature = "hardware", test))]
mod kbus_info;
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
