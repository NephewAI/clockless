//! This module holds `UnavailableReason`: why counting is unavailable, as the code JavaScript sees.

use std::fmt;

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
