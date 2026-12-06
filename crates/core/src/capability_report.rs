//! This module holds `CapabilityReport`: whether counting works here, and if not, why. The
//! classification behind it lives below.

pub mod probe_context;
pub mod unavailable_reason;

use std::hint::black_box;

use tracing::debug;

use crate::{CorePmuSet, CounterTarget, InstructionCounter, ProbeContext, UnavailableReason};

const PROBE_ITERATIONS: u64 = 10_000;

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
        let probe_work = || (0..PROBE_ITERATIONS).map(black_box).sum::<u64>();
        match counter.measure(probe_work) {
            Ok((_, reading)) => {
                context.probe_count = Some(reading.instructions);
                context.probe_enabled = Some(reading.time_enabled);
                context.probe_running = Some(reading.time_running);
            }
            Err(_) => context.probe_count = Some(0),
        }
    }
}
