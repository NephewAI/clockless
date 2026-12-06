//! A process counter includes threads created after it opened.

use std::thread;

use eyre::{Result, eyre};
use instruction_counter_core::{
    CounterTarget, InheritMode, InstructionCounter, TaskId, run_calibration_spin,
};

use super::{assert_clean, count_spin, open_thread_counter};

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
