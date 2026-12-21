use std::thread;

use super::*;

fn current_policy() -> i32 {
    // SAFETY: The call only queries the calling thread and takes no pointers.
    unsafe { libc::sched_getscheduler(0) }
}

#[test]
fn scheduler_change_is_limited_to_calling_thread() {
    let policy_before = current_policy();

    let changed = thread::spawn(|| {
        // Batch needs no privileges, unlike the real-time policies.
        configure_thread_scheduler(SchedPolicy::Batch, 0).unwrap();
        current_policy()
    })
    .join()
    .unwrap();

    assert_eq!(changed, libc::SCHED_BATCH | SCHED_RESET_ON_FORK);
    assert_eq!(current_policy(), policy_before);
}
