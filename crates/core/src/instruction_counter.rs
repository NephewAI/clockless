//! This module holds `InstructionCounter`, the crate's main type, and the pieces it is built from.

pub mod counter_samples;
pub mod counter_target;
pub mod process_threads;
pub mod sample_source;

use tracing::debug;

use crate::{
    CorePmuSet, CounterError, CounterResult, CounterTarget, OpenedCounters, RawSample,
    SampleSource, SummedSample, TaskId,
};

/// # Instruction Counter
///
/// Counts user-space instructions for a target. Counting runs from `new`, `start` takes the
/// baseline, and dropping the counter closes its fds. `S` is where samples come from: real
/// counters, or a fake in tests.
pub struct InstructionCounter<S = OpenedCounters> {
    source: S,
    phase: CounterPhase,
    owner_thread: Option<TaskId>,
    baseline: Vec<RawSample>,
    current: Vec<RawSample>,
    deltas: Vec<RawSample>,
}

impl InstructionCounter {
    /// # New Instruction Counter
    ///
    /// Opens counters for `target` on every core PMU.
    pub fn new(target: CounterTarget) -> CounterResult<Self> {
        let pmus = CorePmuSet::detect_system();
        let counters = OpenedCounters::open(target, &pmus).inspect_err(|error| {
            debug!(scope = ?target, %error, "counter failed to open");
        })?;
        debug!(scope = ?target, threads = counters.count_threads(), hybrid = pmus.is_hybrid(), "counter opened");

        let owner_thread = match target {
            CounterTarget::CurrentThread => Some(TaskId::read_current_thread()),
            CounterTarget::Process { .. } => None,
        };
        Ok(Self::from_source(counters, owner_thread))
    }
}

impl<S: SampleSource> InstructionCounter<S> {
    /// # From Source
    ///
    /// A counter over any sample source. `owner_thread` restricts every call to that thread,
    /// as thread counters must be read in-thread.
    pub fn from_source(source: S, owner_thread: Option<TaskId>) -> Self {
        Self {
            source,
            phase: CounterPhase::Idle,
            owner_thread,
            baseline: Vec::new(),
            current: Vec::new(),
            deltas: Vec::new(),
        }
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
    /// Takes the baseline that `read` and `stop` measure from. It's read into a spare buffer, so
    /// a failed restart keeps the old one, and the read is the last counted step.
    pub fn start(&mut self) -> CounterResult<()> {
        self.check_owner()?;
        self.source.read_thread_samples(&mut self.current)?;
        std::mem::swap(&mut self.baseline, &mut self.current);
        self.phase = CounterPhase::Running;
        Ok(())
    }

    /// # Read Count
    ///
    /// Instructions since `start`, without stopping; after `stop`, the frozen reading. It reads
    /// first, so the arithmetic after it isn't counted.
    pub fn read(&mut self) -> CounterResult<SummedSample> {
        self.check_owner()?;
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
    /// Freezes and returns the reading since `start`.
    pub fn stop(&mut self) -> CounterResult<SummedSample> {
        let reading = self.read()?;
        self.phase = CounterPhase::Stopped(reading);
        Ok(reading)
    }

    fn check_owner(&self) -> CounterResult<()> {
        let caller = TaskId::read_current_thread();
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
enum CounterPhase {
    Idle,
    Running,
    Stopped(SummedSample),
}
