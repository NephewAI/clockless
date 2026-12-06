//! This module holds `ThreadCounters`: one thread's counters, one per core PMU.

use crate::{CorePmuSet, CounterRequest, CounterResult, InheritMode, PerfCounter, TaskId};

/// # Thread Counters
///
/// One thread's counters, one per core PMU. Dropping it closes them.
#[derive(Debug)]
pub struct ThreadCounters {
    /// The thread they count.
    pub thread: TaskId,
    /// One counter per core PMU.
    pub counters: Vec<PerfCounter>,
}

impl ThreadCounters {
    /// # Open Thread Counters
    ///
    /// Opens a counter on every PMU in `pmus` for `thread`.
    pub fn open(thread: TaskId, pmus: &CorePmuSet, inherit: InheritMode) -> CounterResult<Self> {
        let counters = pmus
            .list_pmus()
            .iter()
            .map(|&pmu| {
                PerfCounter::open(&CounterRequest {
                    task: thread,
                    pmu,
                    inherit,
                })
            })
            .collect::<CounterResult<_>>()?;

        Ok(Self { thread, counters })
    }
}
