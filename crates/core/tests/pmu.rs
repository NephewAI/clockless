//! Tests that need a working PMU; run with `--include-ignored`.

use instruction_counter_core::calibration::run_calibration_spin;
use instruction_counter_core::counter::{CounterTarget, InstructionCounter};
use instruction_counter_core::event::{InheritMode, TaskId};
use instruction_counter_core::probe::probe_capability;
use instruction_counter_core::reading::SummedSample;
use proptest::prelude::*;

/// Allowed deviation from a perfectly affine count, in instructions.
const AFFINE_TOLERANCE: i128 = 64;

fn open_thread_counter() -> InstructionCounter {
    InstructionCounter::new(CounterTarget::CurrentThread).expect("thread counter opens")
}

fn count_spin(counter: &mut InstructionCounter, iterations: u64) -> SummedSample {
    counter.start().unwrap();
    run_calibration_spin(iterations);
    counter.stop().unwrap()
}

fn assert_clean(reading: &SummedSample) {
    assert!(!reading.multiplexed, "multiplexed: {reading:?}");
    assert_eq!(reading.time_enabled, reading.time_running);
}

#[test]
#[ignore = "needs a PMU"]
fn reports_counting_available() {
    let outcome = probe_capability();
    assert_eq!(outcome.reason, None, "{outcome:?}");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    #[ignore = "needs a PMU"]
    fn counts_spins_affinely(n in 0u64..200_000, m in 0u64..200_000) {
        let mut counter = open_thread_counter();
        count_spin(&mut counter, 1_000);
        let zero = count_spin(&mut counter, 0);
        let first = count_spin(&mut counter, n);
        let second = count_spin(&mut counter, m);
        let both = count_spin(&mut counter, n + m);
        for reading in [&zero, &first, &second, &both] {
            assert_clean(reading);
        }
        prop_assert!(first.instructions <= both.instructions);
        let residual = i128::from(both.instructions) + i128::from(zero.instructions)
            - i128::from(first.instructions)
            - i128::from(second.instructions);
        prop_assert!(residual.abs() <= AFFINE_TOLERANCE, "residual {residual}");
    }
}

#[test]
#[ignore = "needs a PMU"]
fn repeats_the_same_spin_exactly() {
    let mut counter = open_thread_counter();
    count_spin(&mut counter, 1_000);
    let counts: Vec<u64> = (0..20)
        .map(|_| count_spin(&mut counter, 1_000_000).instructions)
        .collect();
    let spread = counts.iter().max().unwrap() - counts.iter().min().unwrap();
    assert!(spread <= 64, "spread {spread} over {counts:?}");
}

#[test]
#[ignore = "needs a PMU"]
fn counts_threads_spawned_after_opening_the_process() {
    let mut counter = InstructionCounter::new(CounterTarget::Process {
        process: TaskId::read_current_process(),
        inherit: InheritMode::ThreadsOnly,
    })
    .unwrap();
    let solo = count_spin(&mut open_thread_counter(), 5_000_000).instructions;

    counter.start().unwrap();
    std::thread::spawn(|| run_calibration_spin(5_000_000))
        .join()
        .unwrap();
    let reading = counter.stop().unwrap();
    assert_clean(&reading);
    assert!(
        reading.instructions >= solo,
        "process {} < solo {}",
        reading.instructions,
        solo
    );
}
