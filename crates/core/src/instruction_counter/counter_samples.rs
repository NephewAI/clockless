//! This module holds `SummedSample`, a counter's reading, and `RawSample`, one counter value with
//! its times, which readings are summed from.

use std::time::Duration;

use crate::{CounterError, CounterResult};

/// The largest integer a JavaScript number holds exactly, 2^53.
pub const MAX_SAFE_NUMBER: u128 = 1 << 53;

/// How far the kernel's enabled and running clocks may drift apart without multiplexing: a tenth
/// of the shortest multiplexing slice, 1 ms.
pub const CLOCK_SKEW_TOLERANCE: Duration = Duration::from_micros(100);

/// # Summed Sample
///
/// A counter's reading: every thread's sample added up.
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
    /// # Sum Threads
    ///
    /// Adds up one sample per thread.
    pub fn sum_threads(threads: &[RawSample]) -> CounterResult<Self> {
        let overflow = || CounterError::SampleOverflow;

        threads.iter().try_fold(Self::default(), |summed, thread| {
            Ok(Self {
                instructions: summed
                    .instructions
                    .checked_add(thread.value)
                    .ok_or_else(overflow)?,
                time_enabled: summed
                    .time_enabled
                    .checked_add(thread.time_enabled)
                    .ok_or_else(overflow)?,
                time_running: summed
                    .time_running
                    .checked_add(thread.time_running)
                    .ok_or_else(overflow)?,
                multiplexed: summed.multiplexed || thread.is_multiplexed(),
            })
        })
    }
}

/// # Raw Sample
///
/// A counter value and how long it was enabled and actually running: one fd's `read()`, or one
/// thread's reads across its core PMUs merged together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RawSample {
    /// Instructions counted.
    pub value: u64,
    /// How long the counter was enabled while its thread was scheduled.
    pub time_enabled: Duration,
    /// How long the counter actually had a hardware counter.
    pub time_running: Duration,
}

impl RawSample {
    /// # Is Multiplexed
    ///
    /// Whether the counter ran for less time than it was enabled, so its value is incomplete. The
    /// kernel reads the two clocks a moment apart, so running can land a few microseconds either
    /// side of enabled; that's not multiplexing, which loses whole slices.
    pub fn is_multiplexed(&self) -> bool {
        self.time_enabled.saturating_sub(self.time_running) > CLOCK_SKEW_TOLERANCE
    }

    /// # Merge PMU Sample
    ///
    /// Adds another core PMU's read of the same thread. On hybrid CPUs each PMU only counts while
    /// the thread is on its core type, so values and running times add up, while both were
    /// enabled for the same time.
    pub fn merge_pmu_sample(&self, other: &RawSample) -> CounterResult<RawSample> {
        let overflow = || CounterError::SampleOverflow;

        Ok(RawSample {
            value: self.value.checked_add(other.value).ok_or_else(overflow)?,
            time_enabled: self.time_enabled.max(other.time_enabled),
            time_running: self
                .time_running
                .checked_add(other.time_running)
                .ok_or_else(overflow)?,
        })
    }

    /// # Subtract Raw Sample
    ///
    /// This sample minus an earlier one of the same counter or thread.
    pub fn subtract(&self, earlier: &RawSample) -> CounterResult<RawSample> {
        let went_backwards = || CounterError::SampleWentBackwards;

        Ok(RawSample {
            value: self
                .value
                .checked_sub(earlier.value)
                .ok_or_else(went_backwards)?,
            time_enabled: self
                .time_enabled
                .checked_sub(earlier.time_enabled)
                .ok_or_else(went_backwards)?,
            time_running: self
                .time_running
                .checked_sub(earlier.time_running)
                .ok_or_else(went_backwards)?,
        })
    }

    /// # Subtract Every Thread
    ///
    /// Writes `current - baseline` for each thread into `deltas`, reusing its allocation.
    pub fn subtract_every_thread(
        current: &[RawSample],
        baseline: &[RawSample],
        deltas: &mut Vec<RawSample>,
    ) -> CounterResult<()> {
        if current.len() != baseline.len() {
            return Err(CounterError::SampleShapeMismatch);
        }

        deltas.clear();
        for (now, then) in current.iter().zip(baseline) {
            deltas.push(now.subtract(then)?);
        }
        Ok(())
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
    // Through u64, which fits it, since converting a u128 to f64 is a slow library call.
    Ok(value as u64 as f64)
}
