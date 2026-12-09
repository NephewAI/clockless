//! A thread that blocks between bursts of work reads clean, though each block reads both clocks.

use std::{thread, time::Duration};

use eyre::Result;

use super::{assert_clean, open_thread_counter, run_fixed_workload};

/// How often the thread blocks, each block a context switch the kernel reads both clocks around.
const BLOCKS: usize = 1_000;

#[test]
fn keeps_a_thread_that_blocks_between_bursts_clean() -> Result<()> {
    let mut counter = open_thread_counter()?;
    let (_, reading) = counter.measure(|| {
        for _ in 0..BLOCKS {
            run_fixed_workload(100_000);
            thread::sleep(Duration::from_micros(100));
        }
    })?;

    assert_clean(&reading);
    Ok(())
}
