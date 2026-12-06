//! This module wraps one `perf_event_open` counter: the attribute struct the kernel reads, opening
//! a counter on a thread, and reading it back.

use std::{
    fmt, io,
    mem::size_of,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
};

use crate::{
    error::{CounterError, CounterResult},
    pmu::CorePmu,
    sample::RawSample,
};

const PERF_TYPE_HARDWARE: u32 = 0;
const PERF_COUNT_HW_INSTRUCTIONS: u64 = 1;
const PERF_PMU_TYPE_SHIFT: u32 = 32;
const PERF_FORMAT_TOTAL_TIME_ENABLED: u64 = 1 << 0;
const PERF_FORMAT_TOTAL_TIME_RUNNING: u64 = 1 << 1;
const PERF_FLAG_FD_CLOEXEC: libc::c_ulong = 1 << 3;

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

/// # Task Id
///
/// A Linux thread id. A process id is its main thread's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TaskId(pub i32);

impl TaskId {
    /// # Read Current Thread
    ///
    /// The calling thread's id, cached per thread so repeated calls skip the syscall.
    pub fn read_current_thread() -> Self {
        thread_local! {
            static CURRENT: TaskId = TaskId(unsafe { libc::syscall(libc::SYS_gettid) } as i32);
        }
        CURRENT.with(|task| *task)
    }

    /// # Read Current Process
    ///
    /// This process's id.
    pub fn read_current_process() -> Self {
        Self(unsafe { libc::getpid() })
    }
}

impl fmt::Display for TaskId {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "{}", self.0)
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

/// # Event Request
///
/// What to count: user-space instructions of one task on one core PMU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventRequest {
    /// The thread to count.
    pub task: TaskId,
    /// The core PMU to count on.
    pub pmu: CorePmu,
    /// Which tasks created later are also counted.
    pub inherit: InheritMode,
}

impl EventRequest {
    /// # Build Attributes
    ///
    /// The attributes for this request. Kernel, hypervisor and guest code are always excluded.
    pub fn build_attributes(&self) -> PerfEventAttributes {
        use attribute_flags::*;

        let config = match self.pmu {
            CorePmu::Generic => PERF_COUNT_HW_INSTRUCTIONS,
            CorePmu::Hybrid { pmu_type } => {
                (u64::from(pmu_type) << PERF_PMU_TYPE_SHIFT) | PERF_COUNT_HW_INSTRUCTIONS
            }
        };
        let inherit = match self.inherit {
            InheritMode::Disabled => 0,
            InheritMode::ThreadsOnly => INHERIT | INHERIT_THREAD,
            InheritMode::ThreadsAndChildren => INHERIT,
        };

        PerfEventAttributes {
            kind: PERF_TYPE_HARDWARE,
            size: size_of::<PerfEventAttributes>() as u32,
            config,
            read_format: PERF_FORMAT_TOTAL_TIME_ENABLED | PERF_FORMAT_TOTAL_TIME_RUNNING,
            flags: EXCLUDE_KERNEL | EXCLUDE_HV | EXCLUDE_GUEST | inherit,
            ..PerfEventAttributes::default()
        }
    }
}

/// # Event Descriptor
///
/// An open counter. It counts from the moment it opens, and closes when dropped.
#[derive(Debug)]
pub struct EventDescriptor {
    fd: OwnedFd,
}

impl EventDescriptor {
    /// # Open Event Descriptor
    ///
    /// Opens a counter for `request`.
    pub fn open(request: &EventRequest) -> CounterResult<Self> {
        let attributes = request.build_attributes();
        let fd = unsafe {
            libc::syscall(
                libc::SYS_perf_event_open,
                &attributes as *const PerfEventAttributes,
                request.task.0,
                -1 as libc::c_int,
                -1 as libc::c_int,
                PERF_FLAG_FD_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(CounterError::EventOpenFailed {
                thread: request.task,
                source: io::Error::last_os_error(),
            });
        }

        Ok(Self {
            fd: unsafe { OwnedFd::from_raw_fd(fd as i32) },
        })
    }

    /// # Read Sample
    ///
    /// The counter's value with its enabled and running times.
    pub fn read_sample(&self) -> CounterResult<RawSample> {
        let mut words = [0u64; 3];
        let size = size_of::<[u64; 3]>();
        let read = unsafe { libc::read(self.fd.as_raw_fd(), words.as_mut_ptr().cast(), size) };

        if read < 0 {
            return Err(CounterError::EventReadFailed(io::Error::last_os_error()));
        }
        if read as usize != size {
            return Err(CounterError::EventReadFailed(
                io::ErrorKind::UnexpectedEof.into(),
            ));
        }

        Ok(RawSample {
            value: words[0],
            time_enabled: words[1],
            time_running: words[2],
        })
    }
}
