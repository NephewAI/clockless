//! This module holds `InstructionCounter`, the crate's main type, and the pieces it is built from.

pub mod counter_samples;
pub mod counter_state;
pub mod counter_target;
pub mod process_threads;
pub mod sample_source;

use tracing::debug;

use crate::{
    CorePmuSet, CounterResult, CounterState, CounterTarget, OpenedCounters, SummedSample, TaskId,
};

/// # Instruction Counter
///
/// Counts user-space instructions for a target. Counting runs from `new`, `start` takes the
/// baseline, and dropping the counter closes its fds.
pub struct InstructionCounter {
    state: CounterState<OpenedCounters>,
}

impl InstructionCounter {
    /// # New Instruction Counter
    ///
    /// Opens counters for `target` on every core PMU.
    pub fn new(target: CounterTarget) -> CounterResult<Self> {
        let pmus = CorePmuSet::detect_system();
        let events = OpenedCounters::open(target, &pmus).inspect_err(|error| {
            debug!(scope = ?target, %error, "counter failed to open");
        })?;
        debug!(scope = ?target, threads = events.count_threads(), hybrid = pmus.is_hybrid(), "counter opened");

        let owner = match target {
            CounterTarget::CurrentThread => Some(TaskId::read_current_thread()),
            CounterTarget::Process { .. } => None,
        };
        Ok(Self {
            state: CounterState::create(events, owner),
        })
    }

    /// # Measure Work
    ///
    /// Counts the instructions `work` retires: starts, runs it, stops, and returns its output
    /// with the reading.
    ///
    /// ```no_run
    /// use instruction_counter_core::{CounterTarget, InstructionCounter};
    ///
    /// let mut counter = InstructionCounter::new(CounterTarget::CurrentThread)?;
    /// let (total, reading) = counter.measure(|| (0..1_000u64).sum::<u64>())?;
    /// println!("{total} took {} instructions", reading.instructions);
    /// # Ok::<(), instruction_counter_core::CounterError>(())
    /// ```
    pub fn measure<T>(&mut self, work: impl FnOnce() -> T) -> CounterResult<(T, SummedSample)> {
        self.start()?;
        let output = work();
        let reading = self.stop()?;
        Ok((output, reading))
    }

    /// # Start Counting
    ///
    /// Takes the baseline that `read` and `stop` measure from.
    pub fn start(&mut self) -> CounterResult<()> {
        self.state.start_counting(TaskId::read_current_thread())
    }

    /// # Read Count
    ///
    /// Instructions since `start`, without stopping. After `stop`, the frozen reading.
    pub fn read(&mut self) -> CounterResult<SummedSample> {
        self.state.read_delta(TaskId::read_current_thread())
    }

    /// # Stop Counting
    ///
    /// Freezes and returns the reading since `start`.
    pub fn stop(&mut self) -> CounterResult<SummedSample> {
        self.state.stop_counting(TaskId::read_current_thread())
    }
}
