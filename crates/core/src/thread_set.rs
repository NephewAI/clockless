//! This module opens one inherited counter on every thread of a process.
//!
//! A thread created after its creator's counter opened inherits that counter, so it must not get
//! a second one. Each attempt lists the threads, opens them, and lists them again. If a new thread
//! appeared, it may already carry an inherited copy, so every counter is dropped and the attempt
//! starts over.

use std::{fs, io};

use tracing::{debug, warn};

use crate::{
    error::{CounterError, CounterResult},
    event::{EventDescriptor, EventRequest, InheritMode, TaskId},
    pmu::CorePmuSet,
};

/// How many times to try before giving up on a process whose threads keep changing.
pub const MAX_OPEN_ATTEMPTS: usize = 64;

/// # Thread Lister
///
/// Lists the threads of a process.
pub trait ThreadLister {
    /// # List Threads
    ///
    /// The ids of every thread of `process`.
    fn list_threads(&mut self, process: TaskId) -> io::Result<Vec<TaskId>>;
}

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

/// # Proc Thread Lister
///
/// Lists threads from `/proc/<pid>/task`.
pub struct ProcThreadLister;

impl ThreadLister for ProcThreadLister {
    fn list_threads(&mut self, process: TaskId) -> io::Result<Vec<TaskId>> {
        let mut threads = Vec::new();
        for entry in fs::read_dir(format!("/proc/{process}/task"))? {
            if let Some(tid) = entry?
                .file_name()
                .to_str()
                .and_then(|name| name.parse().ok())
            {
                threads.push(TaskId(tid));
            }
        }
        Ok(threads)
    }
}

/// # Thread Events
///
/// One thread's counters, one per core PMU.
#[derive(Debug)]
pub struct ThreadEvents {
    /// The thread they count.
    pub thread: TaskId,
    /// One counter per core PMU.
    pub descriptors: Vec<EventDescriptor>,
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
        let descriptors = self
            .pmus
            .list_pmus()
            .iter()
            .map(|&pmu| {
                EventDescriptor::open(&EventRequest {
                    task: thread,
                    pmu,
                    inherit: self.inherit,
                })
            })
            .collect::<CounterResult<_>>()?;

        Ok(ThreadEvents {
            thread,
            descriptors,
        })
    }
}

/// # Thread Set Opener
///
/// Opens every thread of a process so that each carries exactly one counter per PMU.
pub struct ThreadSetOpener<L, O> {
    /// Lists the process's threads.
    pub lister: L,
    /// Opens a thread's counters.
    pub opener: O,
}

impl<L: ThreadLister, O: EventOpener> ThreadSetOpener<L, O> {
    /// # Open Every Thread
    ///
    /// Opens every thread of `process`, retrying while threads keep appearing.
    pub fn open_every_thread(&mut self, process: TaskId) -> CounterResult<Vec<O::ThreadHandle>> {
        for attempt in 1..=MAX_OPEN_ATTEMPTS {
            let listed = self.list_sorted_threads(process)?;
            let (opened_ids, opened) = self.open_listed_threads(&listed)?;
            if opened.is_empty() {
                return Err(CounterError::NoSuchProcess(process));
            }

            let relisted = match self.list_sorted_threads(process) {
                Err(CounterError::NoSuchProcess(_)) => return Ok(opened),
                other => other?,
            };
            if relisted
                .iter()
                .all(|thread| opened_ids.binary_search(thread).is_ok())
            {
                debug!(%process, attempt, threads = opened.len(), "opened every thread");
                return Ok(opened);
            }

            debug!(%process, attempt, listed = listed.len(), relisted = relisted.len(), "threads appeared while opening; retrying");
        }

        warn!(%process, attempts = MAX_OPEN_ATTEMPTS, "threads kept appearing; giving up");
        Err(CounterError::UnstableThreadSet {
            process,
            attempts: MAX_OPEN_ATTEMPTS,
        })
    }

    fn list_sorted_threads(&mut self, process: TaskId) -> CounterResult<Vec<TaskId>> {
        let mut threads =
            self.lister
                .list_threads(process)
                .map_err(|source| match source.raw_os_error() {
                    Some(libc::ENOENT | libc::ESRCH) => CounterError::NoSuchProcess(process),
                    _ => CounterError::ThreadListFailed { process, source },
                })?;

        threads.sort_unstable();
        threads.dedup();
        Ok(threads)
    }

    /// Threads that exit between listing and opening are skipped.
    fn open_listed_threads(
        &mut self,
        listed: &[TaskId],
    ) -> CounterResult<(Vec<TaskId>, Vec<O::ThreadHandle>)> {
        let mut ids = Vec::with_capacity(listed.len());
        let mut opened = Vec::with_capacity(listed.len());

        for &thread in listed {
            match self.opener.open_thread_events(thread) {
                Ok(handle) => {
                    ids.push(thread);
                    opened.push(handle);
                }
                Err(error) if error.read_errno() == Some(libc::ESRCH) => {}
                Err(error) => return Err(error),
            }
        }

        Ok((ids, opened))
    }
}
