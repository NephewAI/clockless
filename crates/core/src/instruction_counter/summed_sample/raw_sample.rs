//! This module holds `RawSample`: what one `read()` of one counter returns.

use crate::{CounterError, CounterResult};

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
