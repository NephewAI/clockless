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

#![warn(missing_docs)]

pub mod calibration;
pub mod capability;
pub mod counter;
pub mod error;
pub mod event;
pub mod pmu;
pub mod sample;
pub mod thread_set;

pub use capability::{CapabilityReport, UnavailableReason};
pub use counter::{CounterTarget, InstructionCounter};
pub use error::{CounterError, CounterResult};
pub use event::{InheritMode, TaskId};
pub use sample::SummedSample;
