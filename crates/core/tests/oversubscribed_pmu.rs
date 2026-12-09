//! A counter the PMU has to share is flagged. It needs a working PMU, and runs as its own process
//! so its oversubscribed thread can't multiplex the process-wide counters of other tests.

use std::hint::black_box;

use clockless_core::{CounterResult, CounterTarget, InstructionCounter};
use eyre::Result;

/// More counters on one thread than any core PMU has hardware counters for.
const OVERSUBSCRIBED_COUNTERS: usize = 32;
/// Enough work to span many 1 ms multiplexing slices.
const SHARED_ITERATIONS: u64 = 50_000_000;

#[test]
fn flags_counters_the_pmu_has_to_share() -> Result<()> {
    let mut counters = (0..OVERSUBSCRIBED_COUNTERS)
        .map(|_| InstructionCounter::new(CounterTarget::CurrentThread))
        .collect::<CounterResult<Vec<InstructionCounter>>>()?;
    for counter in &mut counters {
        counter.start()?;
    }
    let mut accumulator = 0u64;
    for index in 0..SHARED_ITERATIONS {
        accumulator = black_box(accumulator.wrapping_add(index));
    }
    let readings = counters
        .iter_mut()
        .map(InstructionCounter::stop)
        .collect::<CounterResult<Vec<_>>>()?;

    assert!(
        readings.iter().any(|reading| reading.multiplexed),
        "no reading was flagged: {readings:?}"
    );
    Ok(())
}
