//! This module holds `ProbeContext`, everything that decides why counting failed, and the
//! classification of `CounterError`s that uses it.

use std::fs;

use crate::{CounterError, CounterTarget, UnavailableReason};

/// Paranoid levels above this stop unprivileged processes counting their own threads.
const MAX_UNPRIVILEGED_PARANOID: i32 = 2;

/// # Probe Context
///
/// Everything classification looks at: how opening went, how the probe counted, and the
/// system's paranoid level and seccomp mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProbeContext {
    /// The errno opening failed with, or `None` if it opened.
    pub errno: Option<i32>,
    /// `kernel.perf_event_paranoid`, when readable.
    pub paranoid: Option<i32>,
    /// `Seccomp:` from `/proc/self/status`: 0 none, 1 strict, 2 filter.
    pub seccomp_mode: Option<u8>,
    /// Instructions the probe counted.
    pub probe_count: Option<u64>,
    /// Nanoseconds the probe counter was enabled.
    pub probe_enabled: Option<u64>,
    /// Nanoseconds the probe counter was running.
    pub probe_running: Option<u64>,
    /// Whether the target was another process rather than this thread.
    pub foreign_target: bool,
}

impl ProbeContext {
    /// # Classify Context
    ///
    /// Why counting failed, or `None` if it works.
    pub fn classify(&self) -> Option<UnavailableReason> {
        match self.errno {
            Some(errno) => Some(self.classify_errno(errno)),
            None => self.classify_probe_counts(),
        }
    }

    /// # Read System Context
    ///
    /// A context with this system's paranoid level and seccomp mode filled in.
    pub fn read_system() -> Self {
        Self {
            paranoid: Self::read_paranoid_level(),
            seccomp_mode: Self::read_seccomp_mode(),
            ..Self::default()
        }
    }

    /// # Parse Seccomp Mode
    ///
    /// The `Seccomp:` value from the contents of `/proc/<pid>/status`.
    ///
    /// ```rust
    /// use instruction_counter_core::ProbeContext;
    ///
    /// assert_eq!(ProbeContext::parse_seccomp_mode("Name:\tnode\nSeccomp:\t2\n"), Some(2));
    /// assert_eq!(ProbeContext::parse_seccomp_mode("Name:\tnode\n"), None);
    /// ```
    pub fn parse_seccomp_mode(status: &str) -> Option<u8> {
        status
            .lines()
            .find_map(|line| line.strip_prefix("Seccomp:"))?
            .trim()
            .parse()
            .ok()
    }

    fn classify_errno(&self, errno: i32) -> UnavailableReason {
        let paranoid_blocks = self
            .paranoid
            .is_some_and(|level| level > MAX_UNPRIVILEGED_PARANOID);
        let seccomp_filtered = self.seccomp_mode == Some(2);

        match errno {
            libc::ENOENT | libc::ENODEV | libc::EOPNOTSUPP | libc::EINVAL => {
                UnavailableReason::NoPmu
            }
            libc::ESRCH => UnavailableReason::NoSuchProcess,
            libc::EMFILE | libc::ENFILE | libc::ENOMEM | libc::ENOSPC => {
                UnavailableReason::ResourceLimit
            }
            libc::ENOSYS if seccomp_filtered => UnavailableReason::Seccomp,
            libc::ENOSYS => UnavailableReason::NoPmu,
            libc::EACCES | libc::EPERM if paranoid_blocks => UnavailableReason::Paranoid,
            libc::EACCES | libc::EPERM if seccomp_filtered => UnavailableReason::Seccomp,
            libc::EACCES | libc::EPERM => UnavailableReason::Permission,
            _ => UnavailableReason::UnknownFailure,
        }
    }

    /// A counter that opens but counts nothing, or never runs, means a broken or missing vPMU.
    fn classify_probe_counts(&self) -> Option<UnavailableReason> {
        if self.foreign_target {
            return None;
        }

        let count = self.probe_count.unwrap_or(0);
        let running = self.probe_running.unwrap_or(0);
        if count == 0 || running == 0 {
            return Some(UnavailableReason::NoPmu);
        }
        if Some(running) != self.probe_enabled {
            return Some(UnavailableReason::Multiplexed);
        }
        None
    }

    fn read_paranoid_level() -> Option<i32> {
        fs::read_to_string("/proc/sys/kernel/perf_event_paranoid")
            .ok()?
            .trim()
            .parse()
            .ok()
    }

    fn read_seccomp_mode() -> Option<u8> {
        Self::parse_seccomp_mode(&fs::read_to_string("/proc/self/status").ok()?)
    }
}

impl CounterError {
    /// # Classify Error
    ///
    /// Why opening a counter for `target` failed, as a reason code.
    pub fn classify(&self, target: CounterTarget) -> UnavailableReason {
        if matches!(self, Self::UnstableThreadSet { .. }) {
            return UnavailableReason::UnknownFailure;
        }

        let context = ProbeContext {
            errno: self.read_errno(),
            foreign_target: target.is_foreign(),
            ..ProbeContext::read_system()
        };
        context
            .classify()
            .unwrap_or(UnavailableReason::UnknownFailure)
    }
}
