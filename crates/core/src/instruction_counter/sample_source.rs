//! This module holds `SampleSource`, where `CounterState` gets its samples from, and
//! `OpenedEvents`, the real source backed by open perf counters.

use crate::{
    CorePmuSet, CounterResult, CounterTarget, InheritMode, PerfEventOpener, ProcThreadLister,
    RawSample, TaskId, ThreadEvents, ThreadSetOpener,
};

/// # Sample Source
///
/// Produces one `RawSample` per counted thread.
pub trait SampleSource {
    /// # Read Thread Samples
    ///
    /// Overwrites `into` with one sample per thread, in a stable order.
    fn read_thread_samples(&mut self, into: &mut Vec<RawSample>) -> CounterResult<()>;
}

/// # Opened Events
///
/// The open counters of every counted thread. Dropping it closes them.
#[derive(Debug)]
pub struct OpenedEvents {
    threads: Vec<ThreadEvents>,
}

impl OpenedEvents {
    /// # Open Events
    ///
    /// Opens a counter on every core PMU for each thread of `target`.
    pub fn open(target: CounterTarget, pmus: &CorePmuSet) -> CounterResult<Self> {
        let threads = match target {
            CounterTarget::CurrentThread => vec![ThreadEvents::open(
                TaskId::read_current_thread(),
                pmus,
                InheritMode::Disabled,
            )?],
            CounterTarget::Process { process, inherit } => ThreadSetOpener {
                lister: ProcThreadLister,
                opener: PerfEventOpener { pmus, inherit },
            }
            .open_every_thread(process)?,
        };
        Ok(Self { threads })
    }

    /// # Count Threads
    ///
    /// How many threads were opened (threads created later aren't included).
    pub fn count_threads(&self) -> usize {
        self.threads.len()
    }
}

impl SampleSource for OpenedEvents {
    /// Merges each thread's reads across its core PMUs into one sample.
    fn read_thread_samples(&mut self, into: &mut Vec<RawSample>) -> CounterResult<()> {
        into.clear();
        for thread in &self.threads {
            let mut merged = RawSample::default();
            for descriptor in &thread.descriptors {
                merged = merged.merge_pmu_sample(&descriptor.read_sample()?)?;
            }
            into.push(merged);
        }
        Ok(())
    }
}
