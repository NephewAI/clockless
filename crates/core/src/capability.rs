//! This module decides whether counting works here, and if not, why: no PMU, a paranoid kernel,
//! a seccomp filter, or a permission problem.

use std::{fmt, fs};

use tracing::debug;

use crate::{
    calibration::run_calibration_spin,
    counter::{CounterTarget, InstructionCounter},
    error::CounterError,
    pmu::CorePmuSet,
};

/// Paranoid levels above this stop unprivileged processes counting their own threads.
const MAX_UNPRIVILEGED_PARANOID: i32 = 2;

const PROBE_ITERATIONS: u64 = 10_000;

/// # Unavailable Reason
///
/// Why counting is unavailable, or why a counter could not be opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnavailableReason {
    /// No usable hardware PMU, e.g. a VM or container without a virtual PMU.
    NoPmu,
    /// `kernel.perf_event_paranoid` is above 2.
    Paranoid,
    /// A seccomp filter blocks `perf_event_open`.
    Seccomp,
    /// Something else holds the PMU, so even one counter gets multiplexed.
    Multiplexed,
    /// Denied for another reason: an LSM, capabilities, or another user's process.
    Permission,
    /// The target process doesn't exist.
    NoSuchProcess,
    /// Out of file descriptors or memory.
    ResourceLimit,
    /// Anything else.
    UnknownFailure,
}

impl UnavailableReason {
    /// # Describe Code
    ///
    /// The reason code JavaScript sees, e.g. `no-pmu`.
    pub fn describe_code(self) -> &'static str {
        match self {
            Self::NoPmu => "no-pmu",
            Self::Paranoid => "paranoid",
            Self::Seccomp => "seccomp",
            Self::Multiplexed => "multiplexed",
            Self::Permission => "permission",
            Self::NoSuchProcess => "no-such-process",
            Self::ResourceLimit => "resource-limit",
            Self::UnknownFailure => "unknown",
        }
    }
}

impl fmt::Display for UnavailableReason {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str(self.describe_code())
    }
}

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

    /// # Classify Context
    ///
    /// Why counting failed, or `None` if it works.
    pub fn classify(&self) -> Option<UnavailableReason> {
        match self.errno {
            Some(errno) => Some(self.classify_errno(errno)),
            None => self.classify_probe_counts(),
        }
    }

    /// # Parse Seccomp Mode
    ///
    /// The `Seccomp:` value from the contents of `/proc/<pid>/status`.
    ///
    /// ```rust
    /// use instruction_counter_core::capability::ProbeContext;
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

/// # Capability Report
///
/// Whether this thread can count its own user-space instructions, and why not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapabilityReport {
    /// Why counting is unavailable, or `None` if it works.
    pub reason: Option<UnavailableReason>,
    /// The errno opening failed with, if it failed.
    pub errno: Option<i32>,
    /// `kernel.perf_event_paranoid`, when readable.
    pub paranoid: Option<i32>,
    /// This process's seccomp mode, when readable.
    pub seccomp_mode: Option<u8>,
    /// Whether the CPU has more than one core PMU.
    pub hybrid: bool,
}

impl CapabilityReport {
    /// # Probe Capability
    ///
    /// Opens a thread counter, counts a fixed spin, and classifies what happened.
    pub fn probe() -> Self {
        let mut context = ProbeContext::read_system();
        match InstructionCounter::new(CounterTarget::CurrentThread) {
            Ok(counter) => Self::record_probe_counts(&mut context, counter),
            Err(error) => context.errno = error.read_errno(),
        }

        let report = Self {
            reason: context.classify(),
            errno: context.errno,
            paranoid: context.paranoid,
            seccomp_mode: context.seccomp_mode,
            hybrid: CorePmuSet::detect_system().is_hybrid(),
        };
        debug!(?report, ?context, "capability probed");
        report
    }

    /// # Is Available
    ///
    /// Whether counting works.
    pub fn is_available(&self) -> bool {
        self.reason.is_none()
    }

    fn record_probe_counts(context: &mut ProbeContext, mut counter: InstructionCounter) {
        if counter.start().is_err() {
            context.probe_count = Some(0);
            return;
        }

        run_calibration_spin(PROBE_ITERATIONS);
        if let Ok(reading) = counter.stop() {
            context.probe_count = Some(reading.instructions);
            context.probe_enabled = Some(reading.time_enabled);
            context.probe_running = Some(reading.time_running);
        }
    }
}
