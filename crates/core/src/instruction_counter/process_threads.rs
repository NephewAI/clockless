//! This module opens one inherited counter on every thread of a process.
//!
//! A thread created after its creator's counter opened inherits that counter, so it must not get
//! a second one. Each attempt lists the threads, opens them, and lists them again. If a new thread
//! appeared, it may already carry an inherited copy, so every counter is dropped and the attempt
//! starts over.

use std::{fs, io};

use tracing::{debug, warn};

use crate::{CounterError, CounterResult, TaskId};

/// How many times to try before giving up on a process whose threads keep changing.
pub const MAX_OPEN_ATTEMPTS: usize = 64;

/// # Open Every Thread
///
/// Opens counters on every thread of `process`, retrying while threads keep appearing, so each
/// thread carries exactly one set. `list_threads` lists the process's threads (normally
/// `list_proc_threads`) and `open_thread` opens one thread's counters.
pub fn open_every_thread<T>(
    process: TaskId,
    mut list_threads: impl FnMut(TaskId) -> io::Result<Vec<TaskId>>,
    mut open_thread: impl FnMut(TaskId) -> CounterResult<T>,
) -> CounterResult<Vec<T>> {
    for attempt in 1..=MAX_OPEN_ATTEMPTS {
        let listed = list_sorted_threads(process, &mut list_threads)?;
        let (opened_ids, opened) = open_listed_threads(&listed, &mut open_thread)?;
        if opened.is_empty() {
            return Err(CounterError::NoSuchProcess(process));
        }

        let relisted = match list_sorted_threads(process, &mut list_threads) {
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

/// # List Proc Threads
///
/// The ids of every thread of `process`, from `/proc/<pid>/task`.
pub fn list_proc_threads(process: TaskId) -> io::Result<Vec<TaskId>> {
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

/// Threads that exit between listing and opening are skipped.
fn open_listed_threads<T>(
    listed: &[TaskId],
    open_thread: &mut impl FnMut(TaskId) -> CounterResult<T>,
) -> CounterResult<(Vec<TaskId>, Vec<T>)> {
    let mut ids = Vec::with_capacity(listed.len());
    let mut opened = Vec::with_capacity(listed.len());

    for &thread in listed {
        match open_thread(thread) {
            Ok(counters) => {
                ids.push(thread);
                opened.push(counters);
            }
            Err(error) if error.read_errno() == Some(libc::ESRCH) => {}
            Err(error) => return Err(error),
        }
    }

    Ok((ids, opened))
}
