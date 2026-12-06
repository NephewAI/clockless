//! This module holds `JsCapabilityReport` and `checkNativeCapability`, which tell JavaScript
//! whether counting works here.

use instruction_counter_core::{CapabilityReport, describe_errno};
use napi_derive::napi;

use crate::install_log_subscriber;

/// # JS Capability Report
///
/// `CapabilityReport` for JavaScript.
#[napi(object)]
pub struct JsCapabilityReport {
    /// Whether counting works.
    pub available: bool,
    /// Why not, as a reason code.
    pub reason: Option<String>,
    /// The errno opening failed with, e.g. `EACCES`.
    pub errno: Option<String>,
    /// `kernel.perf_event_paranoid`.
    pub paranoid: Option<i32>,
    /// This process's seccomp mode.
    pub seccomp_mode: Option<u32>,
    /// Whether the CPU has more than one core PMU.
    pub hybrid: bool,
}

/// Probes whether this thread can count.
#[napi]
pub fn check_native_capability() -> JsCapabilityReport {
    install_log_subscriber();
    CapabilityReport::probe().into()
}

impl From<CapabilityReport> for JsCapabilityReport {
    fn from(report: CapabilityReport) -> Self {
        Self {
            available: report.is_available(),
            reason: report
                .reason
                .map(|reason| reason.describe_code().to_string()),
            errno: report.errno.map(|errno| describe_errno(errno).to_string()),
            paranoid: report.paranoid,
            seccomp_mode: report.seccomp_mode.map(u32::from),
            hybrid: report.hybrid,
        }
    }
}
