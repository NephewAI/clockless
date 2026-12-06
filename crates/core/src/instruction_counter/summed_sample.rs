//! This module holds `SummedSample`, a counter's reading, and converting its values to exact
//! JavaScript numbers. The per-thread and per-counter samples it is summed from live below.

pub mod raw_sample;
pub mod task_sample;

use std::time::Duration;

use crate::{CounterError, CounterResult, TaskSample};

/// The largest integer a JavaScript number holds exactly, 2^53.
pub const MAX_SAFE_NUMBER: u128 = 1 << 53;

/// # Summed Sample
///
/// A counter's reading: every thread's samples added up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SummedSample {
    /// Instructions counted.
    pub instructions: u64,
    /// How long counted threads were enabled.
    pub time_enabled: Duration,
    /// How long counted threads had a hardware counter. Equals `time_enabled` when clean.
    pub time_running: Duration,
    /// Whether any thread was multiplexed, so `instructions` is incomplete.
    pub multiplexed: bool,
}

impl SummedSample {
    /// # Sum Tasks
    ///
    /// Adds up every thread's samples.
    pub fn sum_tasks(tasks: &[TaskSample]) -> CounterResult<Self> {
        let overflow = || CounterError::SampleOverflow;

        tasks.iter().try_fold(Self::default(), |summed, task| {
            Ok(Self {
                instructions: summed
                    .instructions
                    .checked_add(task.sum_values()?)
                    .ok_or_else(overflow)?,
                time_enabled: summed
                    .time_enabled
                    .checked_add(task.read_enabled_time())
                    .ok_or_else(overflow)?,
                time_running: summed
                    .time_running
                    .checked_add(task.sum_running_time()?)
                    .ok_or_else(overflow)?,
                multiplexed: summed.multiplexed || task.is_multiplexed(),
            })
        })
    }
}

/// # Convert To Safe Number
///
/// `value` as a JavaScript number, or an error if it would lose precision. Takes instruction
/// counts and `Duration::as_nanos()` alike.
pub fn convert_to_safe_number(value: impl Into<u128>) -> CounterResult<f64> {
    let value = value.into();
    if value > MAX_SAFE_NUMBER {
        return Err(CounterError::PrecisionLoss(value));
    }
    Ok(value as f64)
}
