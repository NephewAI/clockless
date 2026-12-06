//! This module holds `CounterTarget`: what a counter counts.

use crate::{InheritMode, TaskId};

/// # Counter Target
///
/// What a counter counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CounterTarget {
    /// The calling thread only.
    CurrentThread,
    /// Every thread of a process, this one or another.
    Process {
        /// The process to count.
        process: TaskId,
        /// Whether forked processes are counted as well as new threads.
        inherit: InheritMode,
    },
}
