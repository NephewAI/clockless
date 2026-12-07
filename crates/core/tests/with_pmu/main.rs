//! Tests that need a working PMU, so they're ignored unless run with `--include-ignored`.

mod process_counting;
mod user_space_reads;
mod workload_determinism;

use std::hint::black_box;

use instruction_counter_core::{CounterResult, CounterTarget, InstructionCounter, SummedSample};

/// # Run Fixed Workload
///
/// An integer loop that retires the same instructions for the same `iterations` every time.
#[inline(never)]
fn run_fixed_workload(iterations: u64) -> u64 {
    let mut accumulator = 0u64;
    for index in 0..iterations {
        accumulator = black_box(
            accumulator
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(index),
        );
    }
    accumulator
}

/// # Open Thread Counter
///
/// A counter for the calling thread.
fn open_thread_counter() -> CounterResult<InstructionCounter> {
    InstructionCounter::new(CounterTarget::CurrentThread)
}

/// # Count Fixed Workload
///
/// The reading for one fixed workload of `iterations`.
fn count_fixed_workload(
    counter: &mut InstructionCounter,
    iterations: u64,
) -> CounterResult<SummedSample> {
    let (_, reading) = counter.measure(|| run_fixed_workload(iterations))?;
    Ok(reading)
}

/// # Assert Clean
///
/// Fails if the reading was multiplexed.
fn assert_clean(reading: &SummedSample) {
    assert!(!reading.multiplexed, "multiplexed: {reading:?}");
    assert_eq!(reading.time_enabled, reading.time_running);
}
