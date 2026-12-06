//! This module holds the values read from counters and the arithmetic on them: subtracting a
//! baseline, summing threads, and spotting multiplexing.

use arrayvec::ArrayVec;

use crate::error::{CounterError, CounterResult};

/// The most core PMUs a thread can run on (two, on hybrid CPUs).
pub const MAX_CORE_PMUS: usize = 2;

/// The largest integer a JavaScript number holds exactly, 2^53.
pub const MAX_SAFE_NUMBER: u64 = 1 << 53;

/// # Raw Sample
///
/// One counter's `read()`: its value and how long it was enabled and actually running.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RawSample {
    /// Instructions counted.
    pub value: u64,
    /// Nanoseconds the counter was enabled while its task was scheduled.
    pub time_enabled: u64,
    /// Nanoseconds the counter actually had a hardware counter.
    pub time_running: u64,
}

impl RawSample {
    /// # Subtract Raw Sample
    ///
    /// This sample minus an earlier one of the same counter.
    pub fn subtract(&self, earlier: &RawSample) -> CounterResult<RawSample> {
        let subtract = |now: u64, then: u64| {
            now.checked_sub(then)
                .ok_or(CounterError::SampleWentBackwards)
        };

        Ok(RawSample {
            value: subtract(self.value, earlier.value)?,
            time_enabled: subtract(self.time_enabled, earlier.time_enabled)?,
            time_running: subtract(self.time_running, earlier.time_running)?,
        })
    }
}

/// # Task Sample
///
/// One thread's samples, one per core PMU, including the threads it passed its counters to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskSample {
    samples: ArrayVec<RawSample, MAX_CORE_PMUS>,
}

impl TaskSample {
    /// # From Samples
    ///
    /// A thread's samples, one per core PMU. Panics with more than `MAX_CORE_PMUS`.
    pub fn from_samples(samples: &[RawSample]) -> Self {
        Self {
            samples: samples.iter().copied().collect(),
        }
    }

    /// # List Samples
    ///
    /// The per-PMU samples.
    pub fn list_samples(&self) -> &[RawSample] {
        &self.samples
    }

    /// # Sum Values
    ///
    /// Instructions counted across every PMU.
    pub fn sum_values(&self) -> CounterResult<u64> {
        Self::sum_checked(self.samples.iter().map(|sample| sample.value))
    }

    /// # Sum Running Time
    ///
    /// Nanoseconds any PMU was counting.
    pub fn sum_running_time(&self) -> CounterResult<u64> {
        Self::sum_checked(self.samples.iter().map(|sample| sample.time_running))
    }

    /// # Read Enabled Time
    ///
    /// Nanoseconds the thread's counters were enabled; every PMU's counter is enabled together.
    pub fn read_enabled_time(&self) -> u64 {
        self.samples
            .iter()
            .map(|sample| sample.time_enabled)
            .max()
            .unwrap_or(0)
    }

    /// # Is Multiplexed
    ///
    /// Whether the PMUs together ran for a different time than the thread was enabled, which
    /// means the count is incomplete.
    pub fn is_multiplexed(&self) -> bool {
        self.sum_running_time()
            .map_or(true, |running| running != self.read_enabled_time())
    }

    /// # Subtract Task Sample
    ///
    /// This sample minus an earlier one of the same thread.
    pub fn subtract(&self, earlier: &TaskSample) -> CounterResult<TaskSample> {
        if self.samples.len() != earlier.samples.len() {
            return Err(CounterError::SampleShapeMismatch);
        }

        let samples = self
            .samples
            .iter()
            .zip(&earlier.samples)
            .map(|(now, then)| now.subtract(then))
            .collect::<CounterResult<_>>()?;

        Ok(Self { samples })
    }

    /// # Subtract Every Task
    ///
    /// Writes `current - baseline` for each thread into `deltas`, reusing its allocation.
    pub fn subtract_every_task(
        current: &[TaskSample],
        baseline: &[TaskSample],
        deltas: &mut Vec<TaskSample>,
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

    fn sum_checked(mut values: impl Iterator<Item = u64>) -> CounterResult<u64> {
        values.try_fold(0u64, |total, value| {
            total.checked_add(value).ok_or(CounterError::SampleOverflow)
        })
    }
}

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
