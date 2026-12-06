//! Tests that need a working PMU; run them with `--include-ignored`.

use std::thread;

use eyre::{Result, bail, eyre};
use instruction_counter_core::{
    CapabilityReport, CounterResult, CounterTarget, InheritMode, InstructionCounter, SummedSample,
    TaskId, calibration::run_calibration_spin,
};
use proptest::{prelude::*, property_test, test_runner::Config};

/// How far, in instructions, counts may stray from perfectly affine in the spin length.
const AFFINE_TOLERANCE: i128 = 64;

fn open_thread_counter() -> CounterResult<InstructionCounter> {
    InstructionCounter::new(CounterTarget::CurrentThread)
}

fn count_spin(counter: &mut InstructionCounter, iterations: u64) -> CounterResult<SummedSample> {
    let (_, reading) = counter.measure(|| run_calibration_spin(iterations))?;
    Ok(reading)
}

fn assert_clean(reading: &SummedSample) {
    assert!(!reading.multiplexed, "multiplexed: {reading:?}");
    assert_eq!(reading.time_enabled, reading.time_running);
}

#[test]
#[ignore = "needs a PMU"]
fn reports_counting_available() {
    let report = CapabilityReport::probe();
    assert!(report.is_available(), "{report:?}");
}

#[property_test(config = Config { cases: 32, ..Config::default() })]
#[ignore = "needs a PMU"]
fn counts_spins_affinely(
    #[strategy = 0u64..200_000] first: u64,
    #[strategy = 0u64..200_000] second: u64,
) {
    let mut counter = open_thread_counter()?;
    count_spin(&mut counter, 1_000)?;

    let empty = count_spin(&mut counter, 0)?;
    let one = count_spin(&mut counter, first)?;
    let other = count_spin(&mut counter, second)?;
    let both = count_spin(&mut counter, first + second)?;
    for reading in [&empty, &one, &other, &both] {
        assert_clean(reading);
    }

    prop_assert!(one.instructions <= both.instructions);
    let residual = i128::from(both.instructions) + i128::from(empty.instructions)
        - i128::from(one.instructions)
        - i128::from(other.instructions);
    prop_assert!(residual.abs() <= AFFINE_TOLERANCE, "residual {residual}");
}

#[test]
#[ignore = "needs a PMU"]
fn repeats_the_same_spin_exactly() -> Result<()> {
    let mut counter = open_thread_counter()?;
    count_spin(&mut counter, 1_000)?;

    let counts = (0..20)
        .map(|_| Ok(count_spin(&mut counter, 1_000_000)?.instructions))
        .collect::<CounterResult<Vec<u64>>>()?;
    let (Some(max), Some(min)) = (counts.iter().max(), counts.iter().min()) else {
        bail!("no counts were taken");
    };

    assert!(max - min <= 64, "spread {} over {counts:?}", max - min);
    Ok(())
}

#[test]
#[ignore = "needs a PMU"]
fn counts_threads_spawned_after_opening_the_process() -> Result<()> {
    let mut counter = InstructionCounter::new(CounterTarget::Process {
        process: TaskId::read_current_process(),
        inherit: InheritMode::ThreadsOnly,
    })?;
    let solo = count_spin(&mut open_thread_counter()?, 5_000_000)?.instructions;

    let (joined, reading) =
        counter.measure(|| thread::spawn(|| run_calibration_spin(5_000_000)).join())?;
    joined.map_err(|_| eyre!("the spin thread panicked"))?;

    assert_clean(&reading);
    assert!(
        reading.instructions >= solo,
        "process {} < solo {solo}",
        reading.instructions
    );
    Ok(())
}
