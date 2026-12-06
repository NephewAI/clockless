//! This module holds `CounterState`, the start, read and stop logic behind `InstructionCounter`,
//! and `CounterPhase`, where a counter is between start and stop.

use crate::{CounterError, CounterResult, RawSample, SampleSource, SummedSample, TaskId};

/// # Counter State
///
/// Start, read and stop over any sample source, reusing its buffers between reads.
pub struct CounterState<S> {
    source: S,
    phase: CounterPhase,
    owner_thread: Option<TaskId>,
    baseline: Vec<RawSample>,
    current: Vec<RawSample>,
    deltas: Vec<RawSample>,
}

impl<S: SampleSource> CounterState<S> {
    /// # Create Counter State
    ///
    /// `owner_thread` restricts every call to that thread, for thread counters.
    pub fn create(source: S, owner_thread: Option<TaskId>) -> Self {
        Self {
            source,
            phase: CounterPhase::Idle,
            owner_thread,
            baseline: Vec::new(),
            current: Vec::new(),
            deltas: Vec::new(),
        }
    }

    /// # Start Counting
    ///
    /// Takes the baseline. It's the last step, so nothing after it is counted.
    pub fn start_counting(&mut self, caller: TaskId) -> CounterResult<()> {
        self.check_owner(caller)?;
        self.source.read_thread_samples(&mut self.baseline)?;
        self.phase = CounterPhase::Running;
        Ok(())
    }

    /// # Read Delta
    ///
    /// The count since `start`. Reads first, so the arithmetic after it isn't counted.
    pub fn read_delta(&mut self, caller: TaskId) -> CounterResult<SummedSample> {
        self.check_owner(caller)?;
        match self.phase {
            CounterPhase::Idle => Err(CounterError::NotStarted),
            CounterPhase::Stopped(final_reading) => Ok(final_reading),
            CounterPhase::Running => {
                self.source.read_thread_samples(&mut self.current)?;
                RawSample::subtract_every_thread(&self.current, &self.baseline, &mut self.deltas)?;
                SummedSample::sum_threads(&self.deltas)
            }
        }
    }

    /// # Stop Counting
    ///
    /// Freezes and returns the count since `start`.
    pub fn stop_counting(&mut self, caller: TaskId) -> CounterResult<SummedSample> {
        let reading = self.read_delta(caller)?;
        self.phase = CounterPhase::Stopped(reading);
        Ok(reading)
    }

    /// # Read Phase
    ///
    /// Where the counter is between `start` and `stop`.
    pub fn read_phase(&self) -> CounterPhase {
        self.phase
    }

    fn check_owner(&self, caller: TaskId) -> CounterResult<()> {
        match self.owner_thread {
            Some(owner) if owner != caller => Err(CounterError::WrongThread { owner, caller }),
            _ => Ok(()),
        }
    }
}

/// # Counter Phase
///
/// Where a counter is between `start` and `stop`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CounterPhase {
    /// Opened, not started.
    Idle,
    /// Started; reads return the count so far.
    Running,
    /// Stopped; reads return this final reading.
    Stopped(SummedSample),
}
