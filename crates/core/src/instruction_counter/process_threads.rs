//! This module opens one inherited counter on every thread of a process.
//!
//! A thread created after its creator's counter opened inherits that counter, so it must not get
//! a second one. Each attempt lists the threads, opens them, and lists them again. If a new thread
//! appeared, it may already carry an inherited copy, so every counter is dropped and the attempt
//! starts over.

use std::io;

use tracing::{debug, warn};

use crate::{CounterError, CounterResult, TaskId};

/// How many times to try before giving up on a process whose threads keep changing.
pub const MAX_OPEN_ATTEMPTS: usize = 64;

/// # Open Every Thread
///
/// Opens counters on every thread of `process`, retrying while threads keep appearing, so each
/// thread carries exactly one set. `list_threads` lists a process's threads (normally
/// `TaskId::list_threads`) and `open_thread` opens one thread's counters.
pub fn open_every_thread<T>(
    process: TaskId,
    mut list_threads: impl FnMut(TaskId) -> io::Result<Vec<TaskId>>,
    mut open_thread: impl FnMut(TaskId) -> CounterResult<T>,
) -> CounterResult<Vec<T>> {
    for attempt in 1..=MAX_OPEN_ATTEMPTS {
        let opened = OpenedThreads::open(process, &mut list_threads, &mut open_thread)?;
        if opened.is_complete(process, &mut list_threads)? {
            // Every listed thread exited and none appeared: the process is gone or only zombies.
            if opened.counters.is_empty() {
                return Err(CounterError::NoSuchProcess(process));
            }
            debug!(%process, attempt, threads = opened.counters.len(), "opened every thread");
            return Ok(opened.counters);
        }
        debug!(%process, attempt, "threads appeared while opening; retrying");
    }

    warn!(%process, attempts = MAX_OPEN_ATTEMPTS, "threads kept appearing; giving up");
    Err(CounterError::UnstableThreadSet {
        process,
        attempts: MAX_OPEN_ATTEMPTS,
    })
}

/// # Opened Threads
///
/// One attempt: every thread that was listed, in id order, and the counters of those that opened.
struct OpenedThreads<T> {
    listed: Vec<TaskId>,
    counters: Vec<T>,
}

impl<T> OpenedThreads<T> {
    /// Lists the process's threads and opens each, skipping threads that exit in between.
    fn open(
        process: TaskId,
        list_threads: &mut impl FnMut(TaskId) -> io::Result<Vec<TaskId>>,
        open_thread: &mut impl FnMut(TaskId) -> CounterResult<T>,
    ) -> CounterResult<Self> {
        let mut opened = Self {
            listed: Self::list_sorted_threads(process, list_threads)?,
            counters: Vec::new(),
        };
        for &thread in &opened.listed {
            match open_thread(thread) {
                Ok(counters) => opened.counters.push(counters),
                // It exited, maybe leaving a zombie listed, and can't create threads any more.
                Err(error) if error.read_errno() == Some(libc::ESRCH) => {}
                Err(error) => return Err(error),
            }
        }

        Ok(opened)
    }

    /// Whether no thread appeared since listing. A process that has exited can't gain any.
    fn is_complete(
        &self,
        process: TaskId,
        list_threads: &mut impl FnMut(TaskId) -> io::Result<Vec<TaskId>>,
    ) -> CounterResult<bool> {
        match Self::list_sorted_threads(process, list_threads) {
            Ok(relisted) => Ok(relisted
                .iter()
                .all(|thread| self.listed.binary_search(thread).is_ok())),
            Err(CounterError::NoSuchProcess(_)) => Ok(true),
            Err(error) => Err(error),
        }
    }

    fn list_sorted_threads(
        process: TaskId,
        list_threads: &mut impl FnMut(TaskId) -> io::Result<Vec<TaskId>>,
    ) -> CounterResult<Vec<TaskId>> {
        let mut threads = list_threads(process).map_err(|source| match source.raw_os_error() {
            Some(libc::ENOENT | libc::ESRCH) => CounterError::NoSuchProcess(process),
            _ => CounterError::ThreadListFailed { process, source },
        })?;

        threads.sort_unstable();
        threads.dedup();
        Ok(threads)
    }
}
