//! This module holds `SampleSource`, where `CounterState` gets its samples from, and
//! `OpenedEvents`, the real source backed by open perf counters.

use crate::{
    CorePmuSet, CounterResult, CounterTarget, InheritMode, MAX_CORE_PMUS, PerfEventOpener,
    ProcThreadLister, RawSample, TaskId, TaskSample, ThreadEvents, ThreadSetOpener,
};

/// # Sample Source
///
/// Produces one `TaskSample` per counted thread.
pub trait SampleSource {
    /// # Read Task Samples
    ///
    /// Overwrites `into` with one sample per thread, in a stable order.
    fn read_task_samples(&mut self, into: &mut Vec<TaskSample>) -> CounterResult<()>;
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
    fn read_task_samples(&mut self, into: &mut Vec<TaskSample>) -> CounterResult<()> {
        into.clear();
        let mut raw = [RawSample::default(); MAX_CORE_PMUS];

        for thread in &self.threads {
            for (slot, descriptor) in raw.iter_mut().zip(&thread.descriptors) {
                *slot = descriptor.read_sample()?;
            }
            into.push(TaskSample::from_samples(&raw[..thread.descriptors.len()]));
        }
        Ok(())
    }
}
