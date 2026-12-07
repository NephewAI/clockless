//! This module holds the crate's one error type and its `Result` alias, and, with the `napi`
//! feature, its conversion into a JavaScript error.

use std::io;

use thiserror::Error;

use crate::TaskId;

/// # Counter Error
///
/// Everything that can go wrong while opening or reading a counter.
#[derive(Debug, Error)]
pub enum CounterError {
    /// The kernel refused to open a counter.
    #[error("perf_event_open failed for thread {thread}")]
    CounterOpenFailed {
        /// The thread the counter was for.
        thread: TaskId,
        /// The errno it failed with.
        source: io::Error,
    },

    /// `read()` on an open counter failed.
    #[error("reading a counter failed")]
    CounterReadFailed(#[source] io::Error),

    /// `/proc/<pid>/task` could not be listed.
    #[error("listing the threads of process {process} failed")]
    ThreadListFailed {
        /// The process whose threads were listed.
        process: TaskId,
        /// Why listing failed.
        source: io::Error,
    },

    /// The process exited, or never existed.
    #[error("process {0} does not exist")]
    NoSuchProcess(TaskId),

    /// New threads kept appearing while every thread's counter was being opened.
    #[error(
        "threads of process {process} kept appearing while opening counters ({attempts} attempts)"
    )]
    UnstableThreadSet {
        /// The process being opened.
        process: TaskId,
        /// How many times opening was tried.
        attempts: usize,
    },

    /// `read` or `stop` was called before `start`.
    #[error("the counter has not been started; call start() first")]
    NotStarted,

    /// A thread counter was used from another thread, which would count the wrong work.
    #[error("counter opened on thread {owner} was used from thread {caller}")]
    WrongThread {
        /// The thread that opened the counter.
        owner: TaskId,
        /// The thread that used it.
        caller: TaskId,
    },

    /// A counter value overflowed `u64` while summing.
    #[error("summing counter values overflowed u64")]
    SampleOverflow,

    /// A counter value was lower than the baseline it is measured against.
    #[error("a counter went backwards between two reads")]
    SampleWentBackwards,

    /// Two readings cover different threads or PMUs and can't be compared.
    #[error("two readings cover different threads or PMUs")]
    SampleShapeMismatch,

    /// A value is too large to be an exact JavaScript number.
    #[error("{0} exceeds 2^53, the largest exact JavaScript number")]
    PrecisionLoss(u128),
}

/// Result alias for errors from this crate.
pub type CounterResult<T> = std::result::Result<T, CounterError>;

impl CounterError {
    /// # Describe Code
    ///
    /// A short code for this error, as JavaScript sees it: the errno name (e.g. `EPERM`) when the
    /// OS reported one, like Node's own errors, and otherwise one of ours.
    pub fn describe_code(&self) -> &'static str {
        if let Some(errno) = self.read_errno() {
            return describe_errno(errno);
        }
        match self {
            Self::CounterOpenFailed { .. } => "open-failed",
            Self::CounterReadFailed(_) => "read-failed",
            Self::ThreadListFailed { .. } => "thread-list-failed",
            Self::NoSuchProcess(_) => "ESRCH",
            Self::UnstableThreadSet { .. } => "unstable-threads",
            Self::NotStarted => "not-started",
            Self::WrongThread { .. } => "wrong-thread",
            Self::SampleOverflow | Self::SampleWentBackwards | Self::SampleShapeMismatch => {
                "invalid-reading"
            }
            Self::PrecisionLoss(_) => "precision",
        }
    }

    /// # Read Errno
    ///
    /// The OS error number behind this error, if there is one.
    pub fn read_errno(&self) -> Option<i32> {
        match self {
            Self::CounterOpenFailed { source, .. }
            | Self::CounterReadFailed(source)
            | Self::ThreadListFailed { source, .. } => source.raw_os_error(),
            Self::NoSuchProcess(_) => Some(libc::ESRCH),
            _ => None,
        }
    }

    /// # Describe Chain
    ///
    /// This error and every cause behind it on one line, e.g. for a JavaScript error message.
    pub fn describe_chain(&self) -> String {
        let mut description = self.to_string();
        let mut cause = std::error::Error::source(self);
        while let Some(error) = cause {
            description.push_str(": ");
            description.push_str(&error.to_string());
            cause = error.source();
        }
        description
    }
}

/// The symbolic name of an errno, e.g. `EACCES`.
fn describe_errno(errno: i32) -> &'static str {
    match errno {
        libc::EPERM => "EPERM",
        libc::ENOENT => "ENOENT",
        libc::ESRCH => "ESRCH",
        libc::EACCES => "EACCES",
        libc::ENODEV => "ENODEV",
        libc::EINVAL => "EINVAL",
        libc::EMFILE => "EMFILE",
        libc::ENFILE => "ENFILE",
        libc::ENOMEM => "ENOMEM",
        libc::ENOSPC => "ENOSPC",
        libc::ENOSYS => "ENOSYS",
        libc::EOPNOTSUPP => "EOPNOTSUPP",
        libc::EBUSY => "EBUSY",
        _ => "EUNKNOWN",
    }
}

#[cfg(feature = "napi")]
impl From<CounterError> for napi::Error<String> {
    fn from(error: CounterError) -> Self {
        napi::Error::new(error.describe_code().to_string(), error.describe_chain())
    }
}
