//! This module holds `EventDescriptor`, one open `perf_event_open` counter, and the kernel-facing
//! pieces around it: what to open, the attribute struct, thread ids and the CPU's PMUs.

pub mod core_pmu;
pub mod event_attributes;
pub mod event_request;
pub mod task_id;
pub mod thread_events;

use std::{
    io,
    mem::size_of,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    time::Duration,
};

use crate::{CounterError, CounterResult, EventRequest, PerfEventAttributes, RawSample};

const PERF_FLAG_FD_CLOEXEC: libc::c_ulong = 1 << 3;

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
        let attributes = PerfEventAttributes::build(request);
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
            time_enabled: Duration::from_nanos(words[1]),
            time_running: Duration::from_nanos(words[2]),
        })
    }
}
