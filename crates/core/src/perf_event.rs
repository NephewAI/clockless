//! This module holds `PerfCounter`, one open `perf_event_open` counter, and the kernel-facing
//! pieces around it: what to open, thread ids and the CPU's PMUs.

pub mod core_pmu;
pub mod counter_request;
pub mod task_id;
pub mod thread_counters;
pub mod user_counter_page;

use std::{
    io,
    mem::size_of,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    time::Duration,
};

use perf_event_open_sys::{bindings::PERF_FLAG_FD_CLOEXEC, perf_event_open};

use crate::{
    CounterError, CounterRequest, CounterResult, InheritMode, RawSample, TaskId, UserCounterPage,
};

/// # Perf Counter
///
/// An open counter. It counts from the moment it opens, and closes when dropped. A counter on the
/// calling thread is read from user space where the kernel allows it.
#[derive(Debug)]
pub struct PerfCounter {
    user_page: Option<UserCounterPage>,
    fd: OwnedFd,
}

impl PerfCounter {
    /// # Open Perf Counter
    ///
    /// Opens a counter for `request`.
    pub fn open(request: &CounterRequest) -> CounterResult<Self> {
        let mut attributes = request.build_attributes();
        // SAFETY: `attributes` is a fully initialised `perf_event_attr` with its `size` set, and it
        // outlives the call; the kernel only reads it.
        let fd = unsafe {
            perf_event_open(
                &mut attributes,
                request.task.0,
                -1,
                -1,
                PERF_FLAG_FD_CLOEXEC.into(),
            )
        };
        if fd < 0 {
            return Err(CounterError::CounterOpenFailed {
                thread: request.task,
                source: io::Error::last_os_error(),
            });
        }

        // SAFETY: the syscall succeeded, so `fd` is a new descriptor that nothing else owns.
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let on_calling_thread = request.inherit == InheritMode::Disabled
            && request.task == TaskId::read_current_thread();
        Ok(Self {
            user_page: on_calling_thread
                .then(|| UserCounterPage::map(&fd))
                .flatten(),
            fd,
        })
    }

    /// # Read Sample
    ///
    /// The counter's value with its enabled and running times, from user space if possible.
    pub fn read_sample(&self) -> CounterResult<RawSample> {
        if let Some(sample) = self
            .user_page
            .as_ref()
            .and_then(UserCounterPage::read_sample)
        {
            return Ok(sample);
        }
        self.read_sample_from_kernel()
    }

    /// # Is Read From User Space
    ///
    /// Whether `read_sample` uses the mapped page instead of a syscall.
    pub fn is_read_from_user_space(&self) -> bool {
        self.user_page.is_some()
    }

    /// # Read Sample From Kernel
    ///
    /// The same, always with a `read()` syscall.
    pub fn read_sample_from_kernel(&self) -> CounterResult<RawSample> {
        let mut words = [0u64; 3];
        let size = size_of::<[u64; 3]>();
        // SAFETY: `words` is `size` writable bytes, and `self.fd` is open for as long as `self`.
        let read = unsafe { libc::read(self.fd.as_raw_fd(), words.as_mut_ptr().cast(), size) };

        if read < 0 {
            return Err(CounterError::CounterReadFailed(io::Error::last_os_error()));
        }
        if read as usize != size {
            return Err(CounterError::CounterReadFailed(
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
