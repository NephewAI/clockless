//! Counts retired user-space CPU instructions with Linux's `perf_event_open`, for the calling
//! thread, for every thread of this process, or for another process by pid.
//!
//! ```no_run
//! use clockless_core::{CounterTarget, InstructionCounter};
//!
//! let mut counter = InstructionCounter::new(CounterTarget::CurrentThread)?;
//! let (total, reading) = counter.measure(|| (0..1_000u64).sum::<u64>())?;
//! println!("{total} took {} instructions", reading.instructions);
//! # Ok::<(), clockless_core::CounterError>(())
//! ```
//!
//! - `instruction_counter`: opening counters, start, read and stop, and the readings.
//! - `perf_event`: the kernel interface: one counter fd, its attributes, and the CPU's PMUs.
//! - `counter_error`: the crate's error type.
//! - `js_error`: with the `napi` feature, the error JavaScript receives.

#![warn(missing_docs)]

pub mod counter_error;
pub mod instruction_counter;
#[cfg(feature = "napi")]
pub mod js_error;
pub mod perf_event;

pub use counter_error::{CounterError, CounterResult};
pub use instruction_counter::{
    InstructionCounter,
    counter_samples::{
        CLOCK_SKEW_TOLERANCE, MAX_SAFE_NUMBER, RawSample, SummedSample, convert_to_safe_number,
    },
    counter_target::CounterTarget,
    process_threads::{MAX_OPEN_ATTEMPTS, open_every_thread},
    sample_source::{OpenedCounters, SampleSource},
};
#[cfg(feature = "napi")]
pub use js_error::JsErrorCode;
pub use perf_event::{
    PerfCounter,
    core_pmu::{CorePmu, CorePmuSet},
    counter_request::{CounterRequest, InheritMode},
    task_id::TaskId,
    thread_counters::ThreadCounters,
    user_counter_page::{
        PageClock, PageReading, UserCounterPage, read_counter_page, sign_extend_counter,
    },
};
