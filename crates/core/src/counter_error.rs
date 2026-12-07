//! This module holds the crate's one error type and its `Result` alias.

use std::io;

use strum::IntoStaticStr;
use thiserror::Error;

use crate::TaskId;

/// # Counter Error
///
/// Everything that can go wrong while opening or reading a counter. Each variant's `strum` name
/// is its short code, e.g. for JavaScript's `error.code`.
#[derive(Debug, Error, IntoStaticStr)]
pub enum CounterError {
    /// The kernel refused to open a counter.
    #[error("perf_event_open failed for thread {thread}")]
    #[strum(serialize = "open-failed")]
    CounterOpenFailed {
        /// The thread the counter was for.
        thread: TaskId,
        /// The errno it failed with.
        source: io::Error,
    },

    /// `read()` on an open counter failed.
    #[error("reading a counter failed")]
    #[strum(serialize = "read-failed")]
    CounterReadFailed(#[source] io::Error),

    /// `/proc/<pid>/task` could not be listed.
    #[error("listing the threads of process {process} failed")]
    #[strum(serialize = "thread-list-failed")]
    ThreadListFailed {
        /// The process whose threads were listed.
        process: TaskId,
        /// Why listing failed.
        source: io::Error,
    },

    /// The process exited, or never existed.
    #[error("process {0} does not exist")]
    #[strum(serialize = "ESRCH")]
    NoSuchProcess(TaskId),

    /// New threads kept appearing while every thread's counter was being opened.
    #[error(
        "threads of process {process} kept appearing while opening counters ({attempts} attempts)"
    )]
    #[strum(serialize = "unstable-threads")]
    UnstableThreadSet {
        /// The process being opened.
        process: TaskId,
        /// How many times opening was tried.
        attempts: usize,
    },

    /// `read` or `stop` was called before `start`.
    #[error("the counter has not been started; call start() first")]
    #[strum(serialize = "not-started")]
    NotStarted,

    /// A thread counter was used from another thread, which would count the wrong work.
    #[error("counter opened on thread {owner} was used from thread {caller}")]
    #[strum(serialize = "wrong-thread")]
    WrongThread {
        /// The thread that opened the counter.
        owner: TaskId,
        /// The thread that used it.
        caller: TaskId,
    },

    /// A counter value overflowed `u64` while summing.
    #[error("summing counter values overflowed u64")]
    #[strum(serialize = "invalid-reading")]
    SampleOverflow,

    /// A counter value was lower than the baseline it is measured against.
    #[error("a counter went backwards between two reads")]
    #[strum(serialize = "invalid-reading")]
    SampleWentBackwards,

    /// Two readings cover different threads or PMUs and can't be compared.
    #[error("two readings cover different threads or PMUs")]
    #[strum(serialize = "invalid-reading")]
    SampleShapeMismatch,

    /// A value is too large to be an exact JavaScript number.
    #[error("{0} exceeds 2^53, the largest exact JavaScript number")]
    #[strum(serialize = "precision")]
    PrecisionLoss(u128),
}

/// Result alias for errors from this crate.
pub type CounterResult<T> = std::result::Result<T, CounterError>;

impl CounterError {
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
