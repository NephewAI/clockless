//! This module holds `RawSample`: what one `read()` of one counter returns.

use std::time::Duration;

use crate::{CounterError, CounterResult};

/// # Raw Sample
///
/// One counter's `read()`: its value and how long it was enabled and actually running.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RawSample {
    /// Instructions counted.
    pub value: u64,
    /// How long the counter was enabled while its task was scheduled.
    pub time_enabled: Duration,
    /// How long the counter actually had a hardware counter.
    pub time_running: Duration,
}

impl RawSample {
    /// # Subtract Raw Sample
    ///
    /// This sample minus an earlier one of the same counter.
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
}
