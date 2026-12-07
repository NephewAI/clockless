//! Reading a calling-thread counter from user space, checked against the kernel's `read()`.

use clockless_core::{CorePmu, CounterRequest, CounterResult, InheritMode, PerfCounter, TaskId};
use eyre::Result;
use proptest::{prelude::*, property_test, test_runner::Config};

use crate::run_fixed_workload;

/// How far, in instructions, a workload's count may differ between the two ways of reading.
const READ_PATH_TOLERANCE: u64 = 256;

fn open_calling_thread_counter() -> CounterResult<PerfCounter> {
    PerfCounter::open(&CounterRequest {
        task: TaskId::read_current_thread(),
        pmu: CorePmu::Generic,
        inherit: InheritMode::Disabled,
    })
}

#[property_test(config = Config { cases: 32, ..Config::default() })]
fn stays_ordered_with_the_kernel_read(#[strategy = 0u64..100_000] iterations: u64) {
    let counter = open_calling_thread_counter()?;
    run_fixed_workload(iterations);
    let before = counter.read_sample()?;
    let kernel = counter.read_sample_from_kernel()?;
    let after = counter.read_sample()?;

    prop_assert!(before.value <= kernel.value && kernel.value <= after.value);
    prop_assert!(before.time_enabled <= kernel.time_enabled);
    prop_assert!(kernel.time_enabled <= after.time_enabled);
    prop_assert!(before.time_running <= kernel.time_running);
    prop_assert!(kernel.time_running <= after.time_running);
}

#[property_test(config = Config { cases: 32, ..Config::default() })]
fn counts_a_workload_like_the_kernel_read(#[strategy = 0u64..200_000] iterations: u64) {
    let counter = open_calling_thread_counter()?;
    run_fixed_workload(1_000);

    let start = counter.read_sample()?;
    run_fixed_workload(iterations);
    let user = counter.read_sample()?.value - start.value;

    let start = counter.read_sample_from_kernel()?;
    run_fixed_workload(iterations);
    let kernel = counter.read_sample_from_kernel()?.value - start.value;

    prop_assert!(
        user.abs_diff(kernel) <= READ_PATH_TOLERANCE,
        "user {user}, kernel {kernel}"
    );
}

/// An inherited counter also counts other threads, which a user-space read of this thread's page
/// would miss. Whether the calling thread's own counter reads from user space is the hypervisor's
/// call: StarSling's KVM doesn't allow `rdpmc`.
#[test]
fn never_reads_inherited_counters_from_user_space() -> Result<()> {
    let inherited = PerfCounter::open(&CounterRequest {
        task: TaskId::read_current_thread(),
        pmu: CorePmu::Generic,
        inherit: InheritMode::ThreadsOnly,
    })?;
    assert!(!inherited.is_read_from_user_space());
    Ok(())
}
