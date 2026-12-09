//! Tests that need a working PMU; they fail where there isn't one.

mod blocking_threads;
mod process_counting;
mod user_space_reads;
mod workload_determinism;

use std::hint::black_box;

use clockless_core::{
    CLOCK_SKEW_TOLERANCE, CounterResult, CounterTarget, InstructionCounter, SummedSample,
};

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
/// Fails if the reading was multiplexed, or its clocks drifted apart past the skew tolerance.
fn assert_clean(reading: &SummedSample) {
    assert!(!reading.multiplexed, "multiplexed: {reading:?}");
    let gap = reading.time_enabled.abs_diff(reading.time_running);
    assert!(
        gap <= CLOCK_SKEW_TOLERANCE,
        "clocks {gap:?} apart: {reading:?}"
    );
}
