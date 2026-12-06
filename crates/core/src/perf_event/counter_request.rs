//! This module holds `CounterRequest`, what one counter counts, and `InheritMode`, which tasks
//! created later it also counts.

use crate::{CorePmu, TaskId};

/// # Counter Request
///
/// What to count: user-space instructions of one task on one core PMU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CounterRequest {
    /// The thread to count.
    pub task: TaskId,
    /// The core PMU to count on.
    pub pmu: CorePmu,
    /// Which tasks created later are also counted.
    pub inherit: InheritMode,
}

/// # Inherit Mode
///
/// Which tasks created after opening a counter also get counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InheritMode {
    /// Only the task the counter was opened on.
    Disabled,
    /// New threads, but not forked processes.
    ThreadsOnly,
    /// New threads and forked processes.
    ThreadsAndChildren,
}
