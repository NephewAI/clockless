//! This module holds `TaskId`, a Linux thread or process id, and listing a process's threads.

use std::{cell::Cell, fmt, fs, io, sync::Once};

/// # Task Id
///
/// A Linux thread id. A process id is its main thread's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TaskId(pub i32);

impl TaskId {
    /// # Read Current Thread
    ///
    /// The calling thread's id, cached per thread. A fork handler clears the cache in the child,
    /// which would otherwise inherit its parent's id.
    pub fn read_current_thread() -> Self {
        let cached = CACHED_THREAD.get();
        if cached != 0 {
            return Self(cached);
        }

        static REGISTER_FORK_HANDLER: Once = Once::new();
        REGISTER_FORK_HANDLER.call_once(|| {
            // SAFETY: `forget_cached_thread` only resets a const-initialised thread local, which is
            // safe in a forked child, and the handler lives as long as the library.
            unsafe { libc::pthread_atfork(None, None, Some(forget_cached_thread)) };
        });
        // SAFETY: `gettid` has no preconditions.
        let thread = unsafe { libc::gettid() };
        CACHED_THREAD.set(thread);
        Self(thread)
    }

    /// # Read Current Process
    ///
    /// This process's id.
    pub fn read_current_process() -> Self {
        // SAFETY: `getpid` has no preconditions.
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

thread_local! {
    static CACHED_THREAD: Cell<i32> = const { Cell::new(0) };
}

/// Runs in a forked child, on its only thread.
extern "C" fn forget_cached_thread() {
    CACHED_THREAD.set(0);
}

impl fmt::Display for TaskId {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}
