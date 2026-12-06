use crate::calibration::run_calibration_spin;
use crate::classify::{
    ProbeContext, UnavailableReason, classify_probe_outcome, read_paranoid_level, read_seccomp_mode,
};
use crate::counter::{CounterTarget, InstructionCounter, detect_system_pmus};
use tracing::debug;

const PROBE_ITERATIONS: u64 = 10_000;

/// Result of the capability probe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapabilityOutcome {
    pub reason: Option<UnavailableReason>,
    pub errno: Option<i32>,
    pub paranoid: Option<i32>,
    pub seccomp_mode: Option<u8>,
    pub hybrid: bool,
}

/// Opens a thread counter, counts a fixed spin, and classifies what happened.
pub fn probe_capability() -> CapabilityOutcome {
    let mut context = ProbeContext {
        paranoid: read_paranoid_level(),
        seccomp_mode: read_seccomp_mode(),
        ..ProbeContext::default()
    };
    match InstructionCounter::new(CounterTarget::CurrentThread) {
        Ok(counter) => record_probe_counts(&mut context, counter),
        Err(failure) => context.errno = failure.errno,
    }
    let outcome = CapabilityOutcome {
        reason: classify_probe_outcome(&context),
        errno: context.errno,
        paranoid: context.paranoid,
        seccomp_mode: context.seccomp_mode,
        hybrid: detect_system_pmus().is_hybrid(),
    };
    debug!(?outcome, ?context, "capability probed");
    outcome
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
