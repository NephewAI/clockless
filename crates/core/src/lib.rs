//! Counts retired user-space CPU instructions with Linux's `perf_event_open`, for the calling
//! thread, for every thread of this process, or for another process by pid.
//!
//! ```no_run
//! use instruction_counter_core::{CounterTarget, InstructionCounter};
//!
//! let mut counter = InstructionCounter::new(CounterTarget::CurrentThread)?;
//! let (total, reading) = counter.measure(|| (0..1_000u64).sum::<u64>())?;
//! println!("{total} took {} instructions", reading.instructions);
//! # Ok::<(), instruction_counter_core::CounterError>(())
//! ```
//!
//! - `instruction_counter`: opening counters, start, read and stop, and the readings.
//! - `perf_event`: the kernel interface: one counter fd, its attributes, and the CPU's PMUs.
//! - `capability_report`: whether counting works here, and why not.
//! - `counter_error`: the crate's error type.

#![warn(missing_docs)]

pub mod capability_report;
pub mod counter_error;
pub mod instruction_counter;
pub mod perf_event;

pub use capability_report::{
    CapabilityReport, calibration_spin::run_calibration_spin, probe_context::ProbeContext,
    unavailable_reason::UnavailableReason,
};
pub use counter_error::{CounterError, CounterResult, describe_errno};
pub use instruction_counter::{
    InstructionCounter,
    counter_state::{CounterPhase, CounterState},
    counter_target::CounterTarget,
    sample_source::{OpenedEvents, SampleSource},
    summed_sample::{
        MAX_SAFE_NUMBER, SummedSample, convert_to_safe_number,
        raw_sample::RawSample,
        task_sample::{MAX_CORE_PMUS, TaskSample},
    },
    thread_set_opener::{
        MAX_OPEN_ATTEMPTS, ThreadSetOpener,
        event_opener::{EventOpener, PerfEventOpener},
        thread_lister::{ProcThreadLister, ThreadLister},
    },
};
pub use perf_event::{
    EventDescriptor,
    core_pmu::{CorePmu, CorePmuSet},
    event_attributes::{PerfEventAttributes, attribute_flags},
    event_request::{EventRequest, InheritMode},
    task_id::TaskId,
    thread_events::ThreadEvents,
};
