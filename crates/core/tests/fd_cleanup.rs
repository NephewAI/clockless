//! Alone in its own binary, so no other test opens perf fds while it counts them.

use std::fs;

use eyre::Result;
use instruction_counter_core::{CounterTarget, InstructionCounter};

fn count_perf_fds() -> Result<usize> {
    let mut count = 0;
    for entry in fs::read_dir("/proc/self/fd")? {
        if let Ok(target) = fs::read_link(entry?.path())
            && target.to_string_lossy().contains("perf_event")
        {
            count += 1;
        }
    }
    Ok(count)
}

#[test]
#[ignore = "needs a PMU"]
fn closes_its_fds_when_dropped() -> Result<()> {
    let counter = InstructionCounter::new(CounterTarget::CurrentThread)?;
    assert_eq!(count_perf_fds()?, 1);

    drop(counter);
    assert_eq!(count_perf_fds()?, 0);
    Ok(())
}
