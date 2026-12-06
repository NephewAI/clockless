//! This module holds `SampleSource`, where `CounterState` gets its samples from, and
//! `OpenedCounters`, the real source backed by open perf counters.

use crate::{
    CorePmuSet, CounterResult, CounterTarget, InheritMode, RawSample, TaskId, ThreadCounters,
    list_proc_threads, open_every_thread,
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

/// # Opened Counters
///
/// The open counters of every counted thread. Dropping it closes them.
#[derive(Debug)]
pub struct OpenedCounters {
    threads: Vec<ThreadCounters>,
}

impl OpenedCounters {
    /// # Open Counters
    ///
    /// Opens a counter on every core PMU for each thread of `target`.
    pub fn open(target: CounterTarget, pmus: &CorePmuSet) -> CounterResult<Self> {
        let threads = match target {
            CounterTarget::CurrentThread => vec![ThreadCounters::open(
                TaskId::read_current_thread(),
                pmus,
                InheritMode::Disabled,
            )?],
            CounterTarget::Process { process, inherit } => {
                open_every_thread(process, list_proc_threads, |thread| {
                    ThreadCounters::open(thread, pmus, inherit)
                })?
            }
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

impl SampleSource for OpenedCounters {
    /// Merges each thread's reads across its core PMUs into one sample.
    fn read_thread_samples(&mut self, into: &mut Vec<RawSample>) -> CounterResult<()> {
        into.clear();
        for thread in &self.threads {
            let mut merged = RawSample::default();
            for counter in &thread.counters {
                merged = merged.merge_pmu_sample(&counter.read_sample()?)?;
            }
            into.push(merged);
        }
        Ok(())
    }
}
