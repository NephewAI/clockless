//! This module holds `SummedSample`, a counter's reading, and converting its values to exact
//! JavaScript numbers. The per-thread and per-counter samples it is summed from live below.

pub mod raw_sample;
pub mod task_sample;

use crate::{CounterError, CounterResult, TaskSample};

/// The largest integer a JavaScript number holds exactly, 2^53.
pub const MAX_SAFE_NUMBER: u64 = 1 << 53;

/// # Summed Sample
///
/// A counter's reading: every thread's samples added up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SummedSample {
    /// Instructions counted.
    pub instructions: u64,
    /// Nanoseconds counted threads were enabled.
    pub time_enabled: u64,
    /// Nanoseconds counted threads had a hardware counter. Equals `time_enabled` when clean.
    pub time_running: u64,
    /// Whether any thread was multiplexed, so `instructions` is incomplete.
    pub multiplexed: bool,
}

impl SummedSample {
    /// # Sum Tasks
    ///
    /// Adds up every thread's samples.
    pub fn sum_tasks(tasks: &[TaskSample]) -> CounterResult<Self> {
        let add =
            |total: u64, value: u64| total.checked_add(value).ok_or(CounterError::SampleOverflow);

        tasks.iter().try_fold(Self::default(), |summed, task| {
            Ok(Self {
                instructions: add(summed.instructions, task.sum_values()?)?,
                time_enabled: add(summed.time_enabled, task.read_enabled_time())?,
                time_running: add(summed.time_running, task.sum_running_time()?)?,
                multiplexed: summed.multiplexed || task.is_multiplexed(),
            })
        })
    }
}

/// # Convert To Safe Number
///
/// `value` as a JavaScript number, or an error if it would lose precision.
pub fn convert_to_safe_number(value: u64) -> CounterResult<f64> {
    if value > MAX_SAFE_NUMBER {
        return Err(CounterError::PrecisionLoss(value));
    }
    Ok(value as f64)
}
