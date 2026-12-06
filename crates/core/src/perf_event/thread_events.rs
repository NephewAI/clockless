//! This module holds `ThreadEvents`: one thread's counters, one per core PMU.

use crate::{CorePmuSet, CounterResult, EventDescriptor, EventRequest, InheritMode, TaskId};

/// # Thread Events
///
/// One thread's counters, one per core PMU. Dropping it closes them.
#[derive(Debug)]
pub struct ThreadEvents {
    /// The thread they count.
    pub thread: TaskId,
    /// One counter per core PMU.
    pub descriptors: Vec<EventDescriptor>,
}

impl ThreadEvents {
    /// # Open Thread Events
    ///
    /// Opens a counter on every PMU in `pmus` for `thread`.
    pub fn open(thread: TaskId, pmus: &CorePmuSet, inherit: InheritMode) -> CounterResult<Self> {
        let descriptors = pmus
            .list_pmus()
            .iter()
            .map(|&pmu| {
                EventDescriptor::open(&EventRequest {
                    task: thread,
                    pmu,
                    inherit,
                })
            })
            .collect::<CounterResult<_>>()?;

        Ok(Self {
            thread,
            descriptors,
        })
    }
}
