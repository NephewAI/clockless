//! This module holds `TaskSample`: one thread's samples, one per core PMU, and the arithmetic
//! on them: subtracting a baseline, summing PMUs, and spotting multiplexing.

use std::time::Duration;

use arrayvec::ArrayVec;

use crate::{CounterError, CounterResult, RawSample};

/// The most core PMUs a thread can run on (two, on hybrid CPUs).
pub const MAX_CORE_PMUS: usize = 2;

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

    /// # Is Multiplexed
    ///
    /// Whether the PMUs together ran for a different time than the thread was enabled, which
    /// means the count is incomplete.
    pub fn is_multiplexed(&self) -> bool {
        self.sum_running_time()
            .map_or(true, |running| running != self.read_enabled_time())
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

    /// # Sum Values
    ///
    /// Instructions counted across every PMU.
    pub fn sum_values(&self) -> CounterResult<u64> {
        self.samples.iter().try_fold(0u64, |total, sample| {
            total
                .checked_add(sample.value)
                .ok_or(CounterError::SampleOverflow)
        })
    }

    /// # Sum Running Time
    ///
    /// How long any PMU was counting.
    pub fn sum_running_time(&self) -> CounterResult<Duration> {
        self.samples
            .iter()
            .try_fold(Duration::ZERO, |total, sample| {
                total
                    .checked_add(sample.time_running)
                    .ok_or(CounterError::SampleOverflow)
            })
    }

    /// # Read Enabled Time
    ///
    /// How long the thread's counters were enabled; every PMU's counter is enabled together.
    pub fn read_enabled_time(&self) -> Duration {
        self.samples
            .iter()
            .map(|sample| sample.time_enabled)
            .max()
            .unwrap_or_default()
    }

    /// # List Samples
    ///
    /// The per-PMU samples.
    pub fn list_samples(&self) -> &[RawSample] {
        &self.samples
    }
}
