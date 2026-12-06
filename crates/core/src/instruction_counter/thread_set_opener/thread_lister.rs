//! This module holds `ThreadLister`, how `ThreadSetOpener` finds a process's threads, and
//! `ProcThreadLister`, which reads them from `/proc`.

use std::{fs, io};

use crate::TaskId;

/// # Thread Lister
///
/// Lists the threads of a process.
pub trait ThreadLister {
    /// # List Threads
    ///
    /// The ids of every thread of `process`.
    fn list_threads(&mut self, process: TaskId) -> io::Result<Vec<TaskId>>;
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
