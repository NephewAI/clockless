//! This module holds `CounterRequest`, what one counter counts, and `InheritMode`, which tasks
//! created later it also counts.

use std::mem::size_of;

use perf_event_open_sys::bindings::{
    PERF_COUNT_HW_INSTRUCTIONS, PERF_FORMAT_TOTAL_TIME_ENABLED, PERF_FORMAT_TOTAL_TIME_RUNNING,
    PERF_TYPE_HARDWARE, perf_event_attr,
};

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

impl CounterRequest {
    /// # Build Attributes
    ///
    /// The `perf_event_attr` for this request. Kernel, hypervisor and guest code are always
    /// excluded.
    pub fn build_attributes(&self) -> perf_event_attr {
        let mut attributes = perf_event_attr {
            type_: PERF_TYPE_HARDWARE,
            size: size_of::<perf_event_attr>() as u32,
            config: self.pmu.build_config(u64::from(PERF_COUNT_HW_INSTRUCTIONS)),
            read_format: u64::from(PERF_FORMAT_TOTAL_TIME_ENABLED | PERF_FORMAT_TOTAL_TIME_RUNNING),
            ..perf_event_attr::default()
        };
        attributes.set_exclude_kernel(1);
        attributes.set_exclude_hv(1);
        attributes.set_exclude_guest(1);
        attributes.set_inherit(u64::from(self.inherit != InheritMode::Disabled));
        attributes.set_inherit_thread(u64::from(self.inherit == InheritMode::ThreadsOnly));
        attributes
    }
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
