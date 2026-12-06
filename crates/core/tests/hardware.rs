//! Tests that need a working PMU; run them with `--include-ignored`.

use instruction_counter_core::{
    CapabilityReport, CounterTarget, InheritMode, InstructionCounter, SummedSample, TaskId,
    calibration::run_calibration_spin,
};
use proptest::{prelude::*, property_test, test_runner::Config};

/// How far, in instructions, counts may stray from perfectly affine in the spin length.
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
    let report = CapabilityReport::probe();
    assert!(report.is_available(), "{report:?}");
}

#[property_test(config = Config { cases: 32, ..Config::default() })]
#[ignore = "needs a PMU"]
fn counts_spins_affinely(
    #[strategy = 0u64..200_000] first: u64,
    #[strategy = 0u64..200_000] second: u64,
) {
    let mut counter = open_thread_counter();
    count_spin(&mut counter, 1_000);

    let empty = count_spin(&mut counter, 0);
    let one = count_spin(&mut counter, first);
    let other = count_spin(&mut counter, second);
    let both = count_spin(&mut counter, first + second);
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
        "process {} < solo {solo}",
        reading.instructions
    );
}
