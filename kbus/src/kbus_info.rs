//! Read the WAGO module list and process data layout while the device is open.

#[cfg(feature = "hardware")]
use std::{
    mem,
    sync::{Mutex, MutexGuard},
};

#[cfg(feature = "hardware")]
use kbus_sys as ffi;

#[cfg(feature = "hardware")]
use crate::hardware::Hardware;
use crate::{Error, Module, ProcessRegion, Rail, error::Result};

#[cfg(test)]
mod tests;

// LDKC_KBUS_TERMINAL_COUNT_MAX in ldkc_kbus_register_communication.h.
const CAPACITY: usize = 255;

#[cfg(feature = "hardware")]
macro_rules! kbus_info {
    ($method:ident($($arg:expr),* $(,)?)) => {{
        let status = ffi::$method($($arg),*);
        if status == ffi::KbusInfo_KbusInfo_Ok {
            Ok(())
        } else {
            Err(Error::Discovery {
                operation: stringify!($method),
                status,
            })
        }
    }};
}

/// A WAGO information session tied to an open device.
#[cfg(feature = "hardware")]
pub(crate) struct KBusInfo<'a> {
    _device: &'a mut Hardware,
    _guard: MutexGuard<'static, ()>,
}

#[cfg(feature = "hardware")]
impl<'a> KBusInfo<'a> {
    pub(crate) fn new(device: &'a mut Hardware) -> Result<Self> {
        // WAGO shares the information service and its worker across this process.
        // Serialize Create through Destroy even across distinct device handles.
        static LOCK: Mutex<()> = Mutex::new(());
        let guard = LOCK.lock().unwrap_or_else(|err| err.into_inner());
        // SAFETY: The device is open and the guard serializes WAGO sessions.
        unsafe { kbus_info!(ldkc_KbusInfo_Create()) }?;
        Ok(Self {
            _device: device,
            _guard: guard,
        })
    }

    pub(crate) fn read_rail(&self) -> Result<Rail> {
        let status = self.status()?;
        let types = self.terminal_list()?;
        let terminals = self.terminal_info()?;
        build_rail(status.terminal_count, &types, terminals.into_iter())
    }

    fn status(&self) -> Result<Status> {
        // SAFETY: The C status structure contains only unsigned integers.
        let mut status: ffi::tldkc_KbusInfo_Status = unsafe { mem::zeroed() };
        // SAFETY: The session is live and status is writable for the entire call.
        unsafe { kbus_info!(ldkc_KbusInfo_GetStatus(&mut status)) }?;
        Status::new(
            status.TerminalCount,
            status.ErrorCode,
            status.ErrorArg,
            status.ErrorPos,
        )
    }

    fn terminal_list(&self) -> Result<Vec<u16>> {
        // WAGO reports only the number copied. Request full capacity to detect
        // changes in the module count since GetStatus.
        let mut types = vec![0u16; CAPACITY];
        let mut count = 0;
        // SAFETY: The session is live. Both output pointers stay valid for
        // the synchronous call and capacity is the number of u16 entries.
        unsafe {
            kbus_info!(ldkc_KbusInfo_GetTerminalList(
                types.len(),
                types.as_mut_ptr(),
                &mut count,
            ))
        }?;
        check_capacity("GetTerminalList", count)?;
        types.truncate(count);
        Ok(types)
    }

    fn terminal_info(&self) -> Result<Vec<Terminal>> {
        // SAFETY: Terminal records contain only integers and bitfield bytes.
        let mut records: [ffi::tldkc_KbusInfo_TerminalInfo; CAPACITY] = unsafe { mem::zeroed() };
        let mut count = 0;
        // SAFETY: The session is live. Both pointers stay valid throughout
        // the call and WAGO can write at most records.len() records.
        unsafe {
            kbus_info!(ldkc_KbusInfo_GetTerminalInfo(
                records.len(),
                records.as_mut_ptr(),
                &mut count,
            ))
        }?;
        check_capacity("GetTerminalInfo", count)?;
        Ok(records
            .into_iter()
            .take(count)
            .map(|record| Terminal {
                channels: u8::try_from(record.AdditionalInfo.ChannelCount())
                    .expect("WAGO ChannelCount occupies five bits"),
                input_offset: record.OffsetInput_bits,
                input_size: record.SizeInput_bits,
                output_offset: record.OffsetOutput_bits,
                output_size: record.SizeOutput_bits,
            })
            .collect())
    }
}

#[cfg(feature = "hardware")]
impl Drop for KBusInfo<'_> {
    fn drop(&mut self) {
        // SAFETY: One successful Create is paired with this Destroy while
        // the device is open and the session guard is still held.
        unsafe { ffi::ldkc_KbusInfo_Destroy() };
    }
}

fn check_capacity(source_name: &'static str, actual: usize) -> Result<()> {
    if actual > CAPACITY {
        return Err(Error::ModuleCount {
            source_name,
            expected: CAPACITY,
            actual,
        });
    }
    Ok(())
}

#[derive(Debug)]
struct Status {
    terminal_count: usize,
}

impl Status {
    fn new(count: u16, code: u16, argument: u16, position: u16) -> Result<Self> {
        if code != 0 {
            return Err(Error::BusFault {
                code,
                argument,
                position,
            });
        }
        let terminal_count = usize::from(count);
        check_capacity("GetStatus", terminal_count)?;
        Ok(Self { terminal_count })
    }
}

struct Terminal {
    channels: u8,
    input_offset: u16,
    input_size: u16,
    output_offset: u16,
    output_size: u16,
}

fn build_rail(
    count: usize,
    types: &[u16],
    terminals: impl ExactSizeIterator<Item = Terminal>,
) -> Result<Rail> {
    for (source_name, actual) in [
        ("GetTerminalList", types.len()),
        ("GetTerminalInfo", terminals.len()),
    ] {
        if actual != count {
            return Err(Error::ModuleCount {
                source_name,
                expected: count,
                actual,
            });
        }
    }

    let modules = types
        .iter()
        .zip(terminals)
        .map(|(&type_code, terminal)| Module {
            type_code,
            channel_count: terminal.channels,
            inputs: ProcessRegion::new(terminal.input_offset.into(), terminal.input_size.into()),
            outputs: ProcessRegion::new(terminal.output_offset.into(), terminal.output_size.into()),
        })
        .collect::<Vec<_>>();
    Ok(Rail::from_modules(modules)?)
}
