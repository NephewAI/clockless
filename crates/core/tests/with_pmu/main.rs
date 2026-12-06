//! Tests that need a working PMU, so they're ignored unless run with `--include-ignored`.

mod capability_probe;
mod process_counting;
mod spin_determinism;

use instruction_counter_core::{
    CounterResult, CounterTarget, InstructionCounter, SummedSample, run_calibration_spin,
};

/// # Open Thread Counter
///
/// A counter for the calling thread.
fn open_thread_counter() -> CounterResult<InstructionCounter> {
    InstructionCounter::new(CounterTarget::CurrentThread)
}

/// # Count Spin
///
/// The reading for one calibration spin of `iterations`.
fn count_spin(counter: &mut InstructionCounter, iterations: u64) -> CounterResult<SummedSample> {
    let (_, reading) = counter.measure(|| run_calibration_spin(iterations))?;
    Ok(reading)
}

/// # Assert Clean
///
/// Fails if the reading was multiplexed.
fn assert_clean(reading: &SummedSample) {
    assert!(!reading.multiplexed, "multiplexed: {reading:?}");
    assert_eq!(reading.time_enabled, reading.time_running);
}
