//! Alone in its own binary, so no other test opens perf fds while it counts them.

use std::fs;

use instruction_counter_core::counter::{CounterTarget, InstructionCounter};

fn count_perf_fds() -> usize {
    fs::read_dir("/proc/self/fd")
        .unwrap()
        .filter_map(|entry| fs::read_link(entry.ok()?.path()).ok())
        .filter(|target| target.to_string_lossy().contains("perf_event"))
        .count()
}

#[test]
#[ignore = "needs a PMU"]
fn closes_its_fds_when_dropped() {
    let counter =
        InstructionCounter::new(CounterTarget::CurrentThread).expect("thread counter opens");
    assert_eq!(count_perf_fds(), 1);
    drop(counter);
    assert_eq!(count_perf_fds(), 0);
}
