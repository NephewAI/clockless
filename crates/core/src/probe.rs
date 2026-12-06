use std::path::Path;

use crate::calibration::run_calibration_spin;
use crate::classify::{
    ProbeContext, UnavailableReason, classify_probe_outcome, read_paranoid_level, read_seccomp_mode,
};
use crate::counter::{CounterState, CounterTarget, OpenedEventSet, open_event_set};
use crate::event::TaskId;
use crate::pmu::{CorePmuSet, EVENT_SOURCE_DEVICES, detect_core_pmus};
use crate::task_set::TaskSetError;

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

/// Why `open_instruction_counter` failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CounterOpenFailure {
    pub reason: UnavailableReason,
    pub errno: Option<i32>,
    pub paranoid: Option<i32>,
    pub unstable: bool,
}

pub fn detect_system_pmus() -> CorePmuSet {
    detect_core_pmus(Path::new(EVENT_SOURCE_DEVICES))
}

/// Opens a thread counter, counts a fixed spin, and classifies what happened.
pub fn probe_capability() -> CapabilityOutcome {
    let pmus = detect_system_pmus();
    let mut context = ProbeContext {
        paranoid: read_paranoid_level(),
        seccomp_mode: read_seccomp_mode(),
        ..ProbeContext::default()
    };
    match open_event_set(CounterTarget::CurrentThread, &pmus) {
        Ok(events) => record_probe_counts(&mut context, events),
        Err(error) => context.errno = Some(extract_errno(error)),
    }
    CapabilityOutcome {
        reason: classify_probe_outcome(&context),
        errno: context.errno,
        paranoid: context.paranoid,
        seccomp_mode: context.seccomp_mode,
        hybrid: pmus.is_hybrid(),
    }
}

fn record_probe_counts(context: &mut ProbeContext, events: OpenedEventSet) {
    let thread = TaskId::read_current_thread();
    let mut counter = CounterState::create_counter(events, Some(thread));
    if counter.start_counting(thread).is_err() {
        context.probe_count = Some(0);
        return;
    }
    run_calibration_spin(PROBE_ITERATIONS);
    if let Ok(reading) = counter.stop_counting(thread) {
        context.probe_count = Some(reading.instructions);
        context.probe_enabled = Some(reading.time_enabled);
        context.probe_running = Some(reading.time_running);
    }
}

fn extract_errno(error: TaskSetError) -> i32 {
    match error {
        TaskSetError::OpenFailed(failure) => failure.errno,
        TaskSetError::ListFailed { errno } => errno,
        TaskSetError::NoSuchProcess => libc::ESRCH,
        TaskSetError::UnstableTaskSet => libc::EAGAIN,
    }
}

/// Opens a counter and turns any failure into a classified reason.
pub fn open_instruction_counter(
    target: CounterTarget,
) -> Result<CounterState<OpenedEventSet>, CounterOpenFailure> {
    let pmus = detect_system_pmus();
    let owner = match target {
        CounterTarget::CurrentThread => Some(TaskId::read_current_thread()),
        CounterTarget::Process { .. } => None,
    };
    match open_event_set(target, &pmus) {
        Ok(events) => Ok(CounterState::create_counter(events, owner)),
        Err(error) => Err(classify_open_error(error, target)),
    }
}

fn classify_open_error(error: TaskSetError, target: CounterTarget) -> CounterOpenFailure {
    let errno = extract_errno(error);
    let context = ProbeContext {
        errno: Some(errno),
        paranoid: read_paranoid_level(),
        seccomp_mode: read_seccomp_mode(),
        foreign_target: target_is_foreign(target),
        ..ProbeContext::default()
    };
    let unstable = error == TaskSetError::UnstableTaskSet;
    CounterOpenFailure {
        reason: if unstable {
            UnavailableReason::UnknownFailure
        } else {
            classify_probe_outcome(&context).unwrap_or(UnavailableReason::UnknownFailure)
        },
        errno: Some(errno),
        paranoid: context.paranoid,
        unstable,
    }
}

fn target_is_foreign(target: CounterTarget) -> bool {
    match target {
        CounterTarget::CurrentThread => false,
        CounterTarget::Process { process, .. } => process != TaskId::read_current_process(),
    }
}
