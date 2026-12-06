//! This module holds `InstructionCounter`, which opens counters for a target, and the start, read
//! and stop logic behind it.

use tracing::debug;

use crate::{
    error::{CounterError, CounterResult},
    event::{EventDescriptor, EventRequest, InheritMode, TaskId},
    pmu::CorePmuSet,
    sample::{MAX_CORE_PMUS, RawSample, SummedSample, TaskSample},
    thread_set::{PerfEventOpener, ProcThreadLister, ThreadEvents, ThreadSetOpener},
};

/// # Counter Target
///
/// What a counter counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CounterTarget {
    /// The calling thread only.
    CurrentThread,
    /// Every thread of a process, this one or another.
    Process {
        /// The process to count.
        process: TaskId,
        /// Whether forked processes are counted as well as new threads.
        inherit: InheritMode,
    },
}

impl CounterTarget {
    /// # Is Foreign
    ///
    /// Whether the target is a process other than this one.
    pub fn is_foreign(&self) -> bool {
        match self {
            Self::CurrentThread => false,
            Self::Process { process, .. } => *process != TaskId::read_current_process(),
        }
    }
}

/// # Sample Source
///
/// Produces one `TaskSample` per counted thread.
pub trait SampleSource {
    /// # Read Task Samples
    ///
    /// Overwrites `into` with one sample per thread, in a stable order.
    fn read_task_samples(&mut self, into: &mut Vec<TaskSample>) -> CounterResult<()>;
}

/// # Opened Events
///
/// The open counters of every counted thread. Dropping it closes them.
#[derive(Debug)]
pub struct OpenedEvents {
    threads: Vec<ThreadEvents>,
}

impl OpenedEvents {
    /// # Open Events
    ///
    /// Opens a counter on every core PMU for each thread of `target`.
    pub fn open(target: CounterTarget, pmus: &CorePmuSet) -> CounterResult<Self> {
        let threads = match target {
            CounterTarget::CurrentThread => vec![Self::open_current_thread(pmus)?],
            CounterTarget::Process { process, inherit } => ThreadSetOpener {
                lister: ProcThreadLister,
                opener: PerfEventOpener { pmus, inherit },
            }
            .open_every_thread(process)?,
        };
        Ok(Self { threads })
    }

    /// # Count Threads
    ///
    /// How many threads were opened (threads created later aren't included).
    pub fn count_threads(&self) -> usize {
        self.threads.len()
    }

    fn open_current_thread(pmus: &CorePmuSet) -> CounterResult<ThreadEvents> {
        let thread = TaskId::read_current_thread();
        let descriptors = pmus
            .list_pmus()
            .iter()
            .map(|&pmu| {
                EventDescriptor::open(&EventRequest {
                    task: thread,
                    pmu,
                    inherit: InheritMode::Disabled,
                })
            })
            .collect::<CounterResult<_>>()?;

        Ok(ThreadEvents {
            thread,
            descriptors,
        })
    }
}

impl SampleSource for OpenedEvents {
    fn read_task_samples(&mut self, into: &mut Vec<TaskSample>) -> CounterResult<()> {
        into.clear();
        let mut raw = [RawSample::default(); MAX_CORE_PMUS];

        for thread in &self.threads {
            for (slot, descriptor) in raw.iter_mut().zip(&thread.descriptors) {
                *slot = descriptor.read_sample()?;
            }
            into.push(TaskSample::from_samples(&raw[..thread.descriptors.len()]));
        }
        Ok(())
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

/// # Counter State
///
/// Start, read and stop over any sample source, reusing its buffers between reads.
pub struct CounterState<S> {
    source: S,
    phase: CounterPhase,
    owner_thread: Option<TaskId>,
    baseline: Vec<TaskSample>,
    current: Vec<TaskSample>,
    deltas: Vec<TaskSample>,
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

    /// # Read Phase
    ///
    /// Where the counter is between `start` and `stop`.
    pub fn read_phase(&self) -> CounterPhase {
        self.phase
    }

    /// # Start Counting
    ///
    /// Takes the baseline. It's the last step, so nothing after it is counted.
    pub fn start_counting(&mut self, caller: TaskId) -> CounterResult<()> {
        self.check_owner(caller)?;
        self.source.read_task_samples(&mut self.baseline)?;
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
                self.source.read_task_samples(&mut self.current)?;
                TaskSample::subtract_every_task(&self.current, &self.baseline, &mut self.deltas)?;
                SummedSample::sum_tasks(&self.deltas)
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

    fn check_owner(&self, caller: TaskId) -> CounterResult<()> {
        match self.owner_thread {
            Some(owner) if owner != caller => Err(CounterError::WrongThread { owner, caller }),
            _ => Ok(()),
        }
    }
}

/// # Instruction Counter
///
/// Counts user-space instructions for a target. Counting runs from `new`, `start` takes the
/// baseline, and dropping the counter closes its fds.
pub struct InstructionCounter {
    state: CounterState<OpenedEvents>,
}

impl InstructionCounter {
    /// # New Instruction Counter
    ///
    /// Opens counters for `target` on every core PMU.
    pub fn new(target: CounterTarget) -> CounterResult<Self> {
        let pmus = CorePmuSet::detect_system();
        let events = OpenedEvents::open(target, &pmus).inspect_err(|error| {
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
}
