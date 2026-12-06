use std::io;
use std::mem::size_of;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

use crate::pmu::CorePmu;
use crate::reading::RawSample;

const PERF_TYPE_HARDWARE: u32 = 0;
const PERF_COUNT_HW_INSTRUCTIONS: u64 = 1;
const PERF_PMU_TYPE_SHIFT: u32 = 32;
const PERF_FORMAT_TOTAL_TIME_ENABLED: u64 = 1 << 0;
const PERF_FORMAT_TOTAL_TIME_RUNNING: u64 = 1 << 1;
const PERF_FLAG_FD_CLOEXEC: libc::c_ulong = 1 << 3;

const FLAG_INHERIT: u64 = 1 << 1;
const FLAG_EXCLUDE_KERNEL: u64 = 1 << 5;
const FLAG_EXCLUDE_HV: u64 = 1 << 6;
const FLAG_EXCLUDE_GUEST: u64 = 1 << 20;
const FLAG_INHERIT_THREAD: u64 = 1 << 35;

/// A Linux thread id (or a process id, which is its main thread's id).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TaskId(pub i32);

impl TaskId {
    /// The calling thread, cached per thread so repeated calls skip the syscall.
    pub fn read_current_thread() -> Self {
        thread_local! {
            static CURRENT: TaskId = TaskId(unsafe { libc::syscall(libc::SYS_gettid) } as i32);
        }
        CURRENT.with(|task| *task)
    }

    pub fn read_current_process() -> Self {
        TaskId(unsafe { libc::getpid() })
    }
}

/// Which new tasks an event follows after it is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InheritMode {
    Disabled,
    ThreadsOnly,
    ThreadsAndChildren,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventRequest {
    pub task: TaskId,
    pub pmu: CorePmu,
    pub inherit: InheritMode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenFailure {
    pub errno: i32,
    pub task: TaskId,
}

/// `struct perf_event_attr`, `PERF_ATTR_SIZE_VER5` layout.
#[repr(C)]
#[derive(Default)]
struct PerfEventAttr {
    kind: u32,
    size: u32,
    config: u64,
    sample_period: u64,
    sample_type: u64,
    read_format: u64,
    flags: u64,
    wakeup_events: u32,
    bp_type: u32,
    config1: u64,
    config2: u64,
    branch_sample_type: u64,
    sample_regs_user: u64,
    sample_stack_user: u32,
    clockid: i32,
    sample_regs_intr: u64,
    aux_watermark: u32,
    sample_max_stack: u16,
    reserved: u16,
}

const _: () = assert!(size_of::<PerfEventAttr>() == 112);

/// One open perf counter fd.
#[derive(Debug)]
pub struct EventDescriptor {
    fd: OwnedFd,
}

fn build_event_attr(request: &EventRequest) -> PerfEventAttr {
    let config = match request.pmu {
        CorePmu::Generic => PERF_COUNT_HW_INSTRUCTIONS,
        CorePmu::Hybrid { pmu_type } => {
            (u64::from(pmu_type) << PERF_PMU_TYPE_SHIFT) | PERF_COUNT_HW_INSTRUCTIONS
        }
    };
    let inherit = match request.inherit {
        InheritMode::Disabled => 0,
        InheritMode::ThreadsOnly => FLAG_INHERIT | FLAG_INHERIT_THREAD,
        InheritMode::ThreadsAndChildren => FLAG_INHERIT,
    };
    PerfEventAttr {
        kind: PERF_TYPE_HARDWARE,
        size: size_of::<PerfEventAttr>() as u32,
        config,
        read_format: PERF_FORMAT_TOTAL_TIME_ENABLED | PERF_FORMAT_TOTAL_TIME_RUNNING,
        flags: FLAG_EXCLUDE_KERNEL | FLAG_EXCLUDE_HV | FLAG_EXCLUDE_GUEST | inherit,
        ..PerfEventAttr::default()
    }
}

/// Opens a user-space instruction counter on one task; it starts counting immediately.
pub fn open_instruction_event(request: &EventRequest) -> Result<EventDescriptor, OpenFailure> {
    let attr = build_event_attr(request);
    let fd = unsafe {
        libc::syscall(
            libc::SYS_perf_event_open,
            &attr as *const PerfEventAttr,
            request.task.0,
            -1 as libc::c_int,
            -1 as libc::c_int,
            PERF_FLAG_FD_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err(OpenFailure {
            errno: read_last_errno(),
            task: request.task,
        });
    }
    Ok(EventDescriptor {
        fd: unsafe { OwnedFd::from_raw_fd(fd as i32) },
    })
}

fn read_last_errno() -> i32 {
    io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

impl EventDescriptor {
    pub fn read_sample(&self) -> io::Result<RawSample> {
        let mut words = [0u64; 3];
        let size = size_of::<[u64; 3]>();
        let read = unsafe { libc::read(self.fd.as_raw_fd(), words.as_mut_ptr().cast(), size) };
        if read < 0 {
            return Err(io::Error::last_os_error());
        }
        if read as usize != size {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
        }
        Ok(RawSample {
            value: words[0],
            time_enabled: words[1],
            time_running: words[2],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_request(pmu: CorePmu, inherit: InheritMode) -> EventRequest {
        EventRequest {
            task: TaskId(0),
            pmu,
            inherit,
        }
    }

    #[test]
    fn excludes_kernel_hypervisor_and_guest_always() {
        for inherit in [
            InheritMode::Disabled,
            InheritMode::ThreadsOnly,
            InheritMode::ThreadsAndChildren,
        ] {
            let attr = build_event_attr(&build_request(CorePmu::Generic, inherit));
            let excluded = FLAG_EXCLUDE_KERNEL | FLAG_EXCLUDE_HV | FLAG_EXCLUDE_GUEST;
            assert_eq!(attr.flags & excluded, excluded);
            assert_eq!(attr.kind, PERF_TYPE_HARDWARE);
            assert_eq!(attr.size, 112);
        }
    }

    #[test]
    fn sets_inherit_flags_per_mode() {
        let flags = |mode| build_event_attr(&build_request(CorePmu::Generic, mode)).flags;
        assert_eq!(
            flags(InheritMode::Disabled) & (FLAG_INHERIT | FLAG_INHERIT_THREAD),
            0
        );
        assert_eq!(
            flags(InheritMode::ThreadsOnly) & (FLAG_INHERIT | FLAG_INHERIT_THREAD),
            FLAG_INHERIT | FLAG_INHERIT_THREAD
        );
        assert_eq!(
            flags(InheritMode::ThreadsAndChildren) & (FLAG_INHERIT | FLAG_INHERIT_THREAD),
            FLAG_INHERIT
        );
    }

    #[test]
    fn encodes_hybrid_pmu_type_in_the_config() {
        let attr = build_event_attr(&build_request(
            CorePmu::Hybrid { pmu_type: 10 },
            InheritMode::Disabled,
        ));
        assert_eq!(attr.config, (10u64 << 32) | 1);
        let generic = build_event_attr(&build_request(CorePmu::Generic, InheritMode::Disabled));
        assert_eq!(generic.config, 1);
    }
}
