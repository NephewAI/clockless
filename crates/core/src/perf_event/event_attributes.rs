//! This module holds `PerfEventAttributes`, the `perf_event_attr` struct the kernel reads, and
//! the flag bits set in it.

use std::mem::size_of;

use crate::{CorePmu, CounterRequest, InheritMode};

const PERF_TYPE_HARDWARE: u32 = 0;
const PERF_COUNT_HW_INSTRUCTIONS: u64 = 1;
const PERF_PMU_TYPE_SHIFT: u32 = 32;
const PERF_FORMAT_TOTAL_TIME_ENABLED: u64 = 1 << 0;
const PERF_FORMAT_TOTAL_TIME_RUNNING: u64 = 1 << 1;

/// # Perf Event Attributes
///
/// `struct perf_event_attr` with the `PERF_ATTR_SIZE_VER5` layout.
#[repr(C)]
#[derive(Debug, Default)]
#[allow(missing_docs)]
pub struct PerfEventAttributes {
    pub kind: u32,
    pub size: u32,
    pub config: u64,
    pub sample_period: u64,
    pub sample_type: u64,
    pub read_format: u64,
    pub flags: u64,
    pub wakeup_events: u32,
    pub bp_type: u32,
    pub config1: u64,
    pub config2: u64,
    pub branch_sample_type: u64,
    pub sample_regs_user: u64,
    pub sample_stack_user: u32,
    pub clockid: i32,
    pub sample_regs_intr: u64,
    pub aux_watermark: u32,
    pub sample_max_stack: u16,
    pub reserved: u16,
}

const _: () = assert!(size_of::<PerfEventAttributes>() == 112);

impl PerfEventAttributes {
    /// # Build Attributes
    ///
    /// The attributes for `request`. Kernel, hypervisor and guest code are always excluded.
    pub fn build(request: &CounterRequest) -> Self {
        use attribute_flags::*;

        let config = match request.pmu {
            CorePmu::Generic => PERF_COUNT_HW_INSTRUCTIONS,
            CorePmu::Hybrid { pmu_type } => {
                (u64::from(pmu_type) << PERF_PMU_TYPE_SHIFT) | PERF_COUNT_HW_INSTRUCTIONS
            }
        };
        let inherit = match request.inherit {
            InheritMode::Disabled => 0,
            InheritMode::ThreadsOnly => INHERIT | INHERIT_THREAD,
            InheritMode::ThreadsAndChildren => INHERIT,
        };

        Self {
            kind: PERF_TYPE_HARDWARE,
            size: size_of::<Self>() as u32,
            config,
            read_format: PERF_FORMAT_TOTAL_TIME_ENABLED | PERF_FORMAT_TOTAL_TIME_RUNNING,
            flags: EXCLUDE_KERNEL | EXCLUDE_HV | EXCLUDE_GUEST | inherit,
            ..Self::default()
        }
    }
}

/// `perf_event_attr` flag bits, as laid out in `linux/perf_event.h`.
pub mod attribute_flags {
    /// Follow tasks the counted task creates.
    pub const INHERIT: u64 = 1 << 1;
    /// Don't count kernel code.
    pub const EXCLUDE_KERNEL: u64 = 1 << 5;
    /// Don't count hypervisor code.
    pub const EXCLUDE_HV: u64 = 1 << 6;
    /// Don't count code running in a guest.
    pub const EXCLUDE_GUEST: u64 = 1 << 20;
    /// With `INHERIT`, follow new threads only, not forked processes.
    pub const INHERIT_THREAD: u64 = 1 << 35;
}
