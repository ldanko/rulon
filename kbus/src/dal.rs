//! # DAL Wrapper Module
//!
//! This module wraps the raw DAL interface provided by `kbus-sys`
//! in a more ergonomic Rust API. It handles initialization, device scanning,
//! and basic I/O operations with the underlying hardware.
//!
//! The module also defines types for representing devices and application state.

use std::{ffi::CStr, ptr};

use kbus_sys as ffi;

use crate::error::{DalResult, Error, Result};

const MAX_DAL_DEVICES_COUNT: usize = 10;

/// A helper macro that calls a DAL method and converts its return code into a [`Result<()>`].
///
/// The macro expects that the method returns an integer which can be interpreted
/// using [`DalResult`].
macro_rules! dal_method {
    ($obj: ident . $method: ident ($($args: expr),*)) => {
        {
            let method = $obj.interface().$method.expect("validated DAL callback");
            // SAFETY: The DAL table supplies the typed callback. The wrappers
            // pass live buffers with matching sizes for synchronous calls.
            let status = unsafe { method($($args),*) };
            DalResult::from(status).into_result()
        }
    };
}

/// A simple wrapper for a device identifier.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct DeviceId(ffi::tDeviceId);

/// Contains the basic information for a device discovered by the DAL.
#[derive(Debug)]
pub struct DeviceInfo {
    id: DeviceId,
    name: String,
}

impl DeviceInfo {
    /// Returns the unique device identifier.
    pub fn id(&self) -> DeviceId {
        self.id
    }

    /// Returns the device name as a string slice.
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// Represents the state of the PLC application.
#[repr(u32)]
pub enum ApplicationState {
    /// The application is actively running.
    Running = ffi::enApplicationState_ApplicationState_Running,
    /// The application has been stopped.
    Stopped = ffi::enApplicationState_ApplicationState_Stopped,
    /// The application is in an unconfigured state.
    Unconfigured = ffi::enApplicationState_ApplicationState_Unconfigured,
}

/// A safe wrapper around the DAL application interface.
///
/// This type manages the lifecycle of the DAL, including initialization,
/// device scanning, and device management.
pub struct ApplicationDeviceInterface {
    ptr: *mut ffi::tApplicationDeviceInterface,
}

// SAFETY: The pointer refers to DAL's process-wide function table. Moving
// the sole owner preserves exclusive access through the wrapper's &mut methods.
unsafe impl Send for ApplicationDeviceInterface {}

impl ApplicationDeviceInterface {
    fn interface(&self) -> &ffi::tApplicationDeviceInterface {
        // SAFETY: new validates the non-null DAL table. It stays valid
        // through the final Exit call and the reference is tied to self.
        unsafe { &*self.ptr }
    }

    /// Creates a new DAL interface instance, initializes it,
    /// scans for available devices, and builds an internal device map.
    ///
    /// # Errors
    ///
    /// Returns an error if the initialization or scanning fails.
    pub(super) fn new() -> Result<ApplicationDeviceInterface> {
        // SAFETY: This parameterless DAL entry point returns its function table.
        let ptr = unsafe { ffi::adi_GetApplicationInterface() };
        // SAFETY: DAL provides an initialized, aligned table for this ABI.
        let interface = unsafe { ptr.as_ref() }.ok_or(Error::DalError)?;
        if interface.Init.is_none()
            || interface.Exit.is_none()
            || interface.ScanDevices.is_none()
            || interface.GetDeviceList.is_none()
            || interface.OpenDevice.is_none()
            || interface.CloseDevice.is_none()
            || interface.GetIoSizes.is_none()
            || interface.WriteStart.is_none()
            || interface.WriteBit.is_none()
            || interface.WriteBool.is_none()
            || interface.WriteBytes.is_none()
            || interface.WriteEnd.is_none()
            || interface.ReadStart.is_none()
            || interface.ReadBit.is_none()
            || interface.ReadBool.is_none()
            || interface.ReadBytes.is_none()
            || interface.ReadEnd.is_none()
            || interface.ApplicationStateChanged.is_none()
            || interface.CallDeviceSpecificFunction.is_none()
        {
            return Err(Error::Unimplemented);
        }
        let mut adi = Self { ptr };
        adi.init()?;
        adi.scan_devices()?;
        Ok(adi)
    }

    /// Initializes the DAL. Fails in case another instance is already running.
    fn init(&mut self) -> Result<()> {
        dal_method!(self.Init())
    }

    /// Cleans up and exits the DAL.
    fn exit(&mut self) {
        // Doc says `Exit` never fails. But even if it's not true, can't do
        // anything in this case.
        let _ = dal_method!(self.Exit());
    }

    /// Scans the device library path for available devices.
    ///
    /// Checks all shared objects contained in the device library search path
    /// (default path is /usr/lib/dal) and calls their initialisation
    /// functions.
    ///
    /// After this call to `fn get_device_list()` returns a list of all
    /// found devices along with their error states.  
    fn scan_devices(&mut self) -> Result<()> {
        dal_method!(self.ScanDevices())
    }

    /// Retrieves the list of devices discovered by the DAL.
    pub(super) fn get_device_list(&mut self) -> Result<Vec<DeviceInfo>> {
        let mut device_list = [ffi::tDeviceInfo {
            DeviceId: 0,
            DeviceName: ptr::null(),
        }; MAX_DAL_DEVICES_COUNT];
        let mut devices_found = 0usize;

        dal_method!(self.GetDeviceList(
            device_list.len(),
            device_list.as_mut_ptr(),
            &mut devices_found
        ))?;
        device_list
            .iter()
            .take(devices_found)
            .map(|d| {
                if d.DeviceName.is_null() {
                    return Err(Error::DalError);
                }
                // SAFETY: DAL supplies a NUL-terminated device name valid until
                // the next scan or shutdown. Copy it before either can occur.
                let name = unsafe { CStr::from_ptr(d.DeviceName) };
                Ok(DeviceInfo {
                    id: DeviceId(d.DeviceId),
                    name: name.to_string_lossy().into_owned(),
                })
            })
            .collect()
    }

    /// Opens the specified device.
    pub(super) fn open_device(&mut self, device_id: DeviceId) -> Result<()> {
        dal_method!(self.OpenDevice(device_id.0))
    }

    /// Closes the specified device.
    pub(super) fn close_device(&mut self, device_id: DeviceId) -> Result<()> {
        dal_method!(self.CloseDevice(device_id.0))
    }

    /// Retrieves the I/O sizes for a device.
    ///
    /// # Returns
    ///
    /// A tuple `(input_size, output_size)`.
    pub(super) fn get_io_sizes(&mut self, device_id: DeviceId) -> Result<(u32, u32)> {
        let mut input_size = 0;
        let mut output_size = 0;

        dal_method!(self.GetIoSizes(device_id.0, &mut input_size, &mut output_size))?;
        Ok((input_size, output_size))
    }

    /// Starts the process data write operation.
    pub(super) fn write_start(&mut self, device_id: DeviceId, task_id: u32) -> Result<()> {
        dal_method!(self.WriteStart(device_id.0, task_id))
    }

    /// Writes a single bit at the given offset.
    pub(super) fn write_bit(
        &mut self,
        device_id: DeviceId,
        task_id: u32,
        bit_offset: u32,
        data: &mut u8,
    ) -> Result<()> {
        dal_method!(self.WriteBit(device_id.0, task_id, bit_offset, data))
    }

    /// Writes a boolean value at the given offset.
    pub(super) fn write_bool(
        &mut self,
        device_id: DeviceId,
        task_id: u32,
        bit_offset: u32,
        value: bool,
    ) -> Result<()> {
        dal_method!(self.WriteBool(device_id.0, task_id, bit_offset, value))
    }

    /// Writes a sequence of bytes starting at the specified offset.
    pub(super) fn write_bytes(
        &mut self,
        device_id: DeviceId,
        task_id: u32,
        offset: u32,
        data: &mut [u8],
    ) -> Result<()> {
        let len = u32::try_from(data.len()).map_err(|_| Error::DalError)?;
        dal_method!(self.WriteBytes(device_id.0, task_id, offset, len, data.as_mut_ptr()))
    }

    /// Ends the process data write operation.
    pub(super) fn write_end(&mut self, id: DeviceId, task_id: u32) -> Result<()> {
        dal_method!(self.WriteEnd(id.0, task_id))
    }

    /// Starts the process data read operation.
    pub(super) fn read_start(&mut self, device_id: DeviceId, task_id: u32) -> Result<()> {
        dal_method!(self.ReadStart(device_id.0, task_id))
    }

    /// Reads a single bit from the specified offset.
    pub(super) fn read_bit(
        &mut self,
        device_id: DeviceId,
        task_id: u32,
        bit_offset: u32,
        data: &mut u8,
    ) -> Result<()> {
        dal_method!(self.ReadBit(device_id.0, task_id, bit_offset, data))
    }

    /// Reads a boolean value from the specified offset.
    pub(super) fn read_bool(
        &mut self,
        device_id: DeviceId,
        task_id: u32,
        bit_offset: u32,
        value: &mut bool,
    ) -> Result<()> {
        dal_method!(self.ReadBool(device_id.0, task_id, bit_offset, value))
    }

    /// Reads a sequence of bytes from the device starting at the specified offset.
    pub(super) fn read_bytes(
        &mut self,
        device_id: DeviceId,
        task_id: u32,
        offset: u32,
        data: &mut [u8],
    ) -> Result<()> {
        let len = u32::try_from(data.len()).map_err(|_| Error::DalError)?;
        dal_method!(self.ReadBytes(device_id.0, task_id, offset, len, data.as_mut_ptr()))
    }

    /// Ends the process data read operation.
    pub(super) fn read_end(&mut self, device_id: DeviceId, task_id: u32) -> Result<()> {
        dal_method!(self.ReadEnd(device_id.0, task_id))
    }

    /// Sets the application state.
    ///
    /// The device is expected to react to the new state accordingly.
    ///
    /// Fails when at least one device returned an error.
    pub(super) fn application_state_changed(&mut self, event: ApplicationState) -> Result<()> {
        let event = ffi::tApplicationStateChangedEvent {
            State: event as u32,
        };
        dal_method!(self.ApplicationStateChanged(event))
    }

    /// Exchange process data through the DAL device-specific entry point.
    pub(super) fn push(&mut self) -> Result<()> {
        // FW32's libpackbus_Push takes no arguments and returns int32_t.
        // Keep a failure result if the DAL leaves the return slot untouched.
        let mut status = ffi::DAL_FAILURE;
        dal_method!(self.CallDeviceSpecificFunction(
            c"libpackbus_Push".as_ptr(),
            ptr::from_mut(&mut status).cast()
        ))?;
        DalResult::from(status).into_result()
    }
}

impl Drop for ApplicationDeviceInterface {
    fn drop(&mut self) {
        self.exit();
    }
}
