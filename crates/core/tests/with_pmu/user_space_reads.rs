//! Reading a calling-thread counter from user space, checked against the kernel's `read()`.

use eyre::Result;
use instruction_counter_core::{CorePmu, CounterRequest, InheritMode, PerfCounter, TaskId};

use crate::run_fixed_workload;

fn open_calling_thread_counter() -> Result<PerfCounter> {
    Ok(PerfCounter::open(&CounterRequest {
        task: TaskId::read_current_thread(),
        pmu: CorePmu::Generic,
        inherit: InheritMode::Disabled,
    })?)
}

#[test]
#[ignore = "needs a PMU"]
fn agrees_with_the_kernel_read_it_replaces() -> Result<()> {
    let counter = open_calling_thread_counter()?;
    for _ in 0..1_000 {
        run_fixed_workload(1_000);
        let before = counter.read_sample()?;
        let kernel = counter.read_sample_from_kernel()?;
        let after = counter.read_sample()?;

        assert!(before.value <= kernel.value && kernel.value <= after.value);
        assert!(before.time_enabled <= kernel.time_enabled);
        assert!(kernel.time_enabled <= after.time_enabled);
        assert!(before.time_running <= kernel.time_running);
        assert!(kernel.time_running <= after.time_running);
    }
    Ok(())
}

#[test]
#[ignore = "needs a PMU"]
fn reads_only_calling_thread_counters_from_user_space() -> Result<()> {
    let own = open_calling_thread_counter()?;
    let inherited = PerfCounter::open(&CounterRequest {
        task: TaskId::read_current_thread(),
        pmu: CorePmu::Generic,
        inherit: InheritMode::ThreadsOnly,
    })?;

    if cfg!(target_arch = "x86_64") && std::env::var_os("IC_REQUIRE_USER_READS").is_some() {
        assert!(
            own.is_read_from_user_space(),
            "rdpmc reads aren't available"
        );
    }
    assert!(!inherited.is_read_from_user_space());
    Ok(())
}
