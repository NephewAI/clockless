//! This module holds `TaskId`, a Linux thread or process id, and listing a process's threads.

use std::{fmt, fs, io};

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

    /// # List Threads
    ///
    /// The ids of every thread of this process, from `/proc/<pid>/task`.
    pub fn list_threads(self) -> io::Result<Vec<TaskId>> {
        let mut threads = Vec::new();
        for entry in fs::read_dir(format!("/proc/{self}/task"))? {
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

impl fmt::Display for TaskId {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}
