//! This module holds `EventOpener`, how `ThreadSetOpener` opens one thread's counters, and
//! `PerfEventOpener`, which opens real perf counters.

use crate::{CorePmuSet, CounterResult, InheritMode, TaskId, ThreadEvents};

/// # Event Opener
///
/// Opens the counters for one thread.
pub trait EventOpener {
    /// What opening a thread produces.
    type ThreadHandle;

    /// # Open Thread Events
    ///
    /// Opens the counters for `thread`.
    fn open_thread_events(&mut self, thread: TaskId) -> CounterResult<Self::ThreadHandle>;
}

/// # Perf Event Opener
///
/// Opens a counter on every core PMU with one inherit mode.
pub struct PerfEventOpener<'a> {
    /// The PMUs to open a counter on.
    pub pmus: &'a CorePmuSet,
    /// Which tasks created later are also counted.
    pub inherit: InheritMode,
}

impl EventOpener for PerfEventOpener<'_> {
    type ThreadHandle = ThreadEvents;

    fn open_thread_events(&mut self, thread: TaskId) -> CounterResult<ThreadEvents> {
        ThreadEvents::open(thread, self.pmus, self.inherit)
    }
}
