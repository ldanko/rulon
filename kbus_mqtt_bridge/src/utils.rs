/// Utility functions and constants for the KBUS MQTT bridge.
///
/// This module provides utilities for system configuration and constants
/// used throughout the application, particularly for scheduler settings.
use std::io;

#[cfg(test)]
mod tests;

/// Scheduling policies available for process scheduling.
///
/// These correspond to the Linux scheduling policies defined in `sched.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum SchedPolicy {
    /// First-in, first-out real-time scheduling policy.
    ///
    /// Processes scheduled with FIFO policy will run until they complete
    /// or voluntarily yield, unless preempted by a higher-priority process.
    Fifo = libc::SCHED_FIFO,

    /// Round-robin real-time scheduling policy.
    ///
    /// Similar to FIFO but with time-slicing between processes of equal priority.
    RoundRobin = libc::SCHED_RR,

    /// Standard time-sharing scheduling policy.
    ///
    /// Default Linux scheduling policy for normal processes.
    Other = libc::SCHED_OTHER,

    /// Batch scheduling policy for CPU-intensive background work.
    Batch = libc::SCHED_BATCH,

    /// Scheduling policy for very low priority background tasks.
    Idle = libc::SCHED_IDLE,

    /// Deadline scheduling policy for periodic real-time tasks.
    Deadline = libc::SCHED_DEADLINE,
}

/// # Priority Constants
/// Priority values used for configuring the scheduler.
///
/// ## Constants
/// * `KBUS_MAINPRIO` - Priority level (40) for the main KBUS processing loop.
pub const KBUS_MAINPRIO: i32 = 40;

/// Resets real-time scheduling to the default in threads created by the caller.
///
/// The value comes from `linux/sched.h`. The `libc` crate lacks it for glibc.
pub const SCHED_RESET_ON_FORK: i32 = 0x4000_0000;

/// Configures the scheduling policy and priority of the calling thread.
///
/// Linux applies the setting to one thread. Other threads of the process keep
/// their policy. [`SCHED_RESET_ON_FORK`] stops threads created later by the
/// caller from inheriting a real-time policy.
///
/// # Arguments
///
/// * `policy` - The scheduling policy to set (as a `SchedPolicy` enum value)
/// * `priority` - The priority level to assign (higher values = higher priority)
///
/// # Errors
///
/// May return an `io::Error` if the scheduler cannot be configured. Common error cases include:
/// * Permission denied (EPERM) - The calling thread lacks the required privileges
/// * Invalid argument (EINVAL) - The specified policy or priority value is invalid
pub fn configure_thread_scheduler(policy: SchedPolicy, priority: i32) -> Result<(), io::Error> {
    let s_param = libc::sched_param {
        sched_priority: priority,
    };
    // SAFETY: The initialized parameter remains readable for the synchronous call.
    if unsafe { libc::sched_setscheduler(0, policy as i32 | SCHED_RESET_ON_FORK, &s_param) } == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
