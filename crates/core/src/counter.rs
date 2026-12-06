use std::io;
use std::path::Path;

use crate::classify::{
    ProbeContext, UnavailableReason, classify_probe_outcome, read_paranoid_level, read_seccomp_mode,
};
use crate::event::{EventRequest, InheritMode, TaskId};
use crate::pmu::{CorePmuSet, EVENT_SOURCE_DEVICES, detect_core_pmus};
use crate::reading::{
    SampleArithmeticError, SummedSample, TaskSample, subtract_task_samples, sum_task_samples,
};
use crate::task_set::{
    PerfEventOpener, ProcTaskLister, TaskEvents, TaskSetError, open_stable_task_set,
};
use tracing::debug;

/// Anything that can produce one `TaskSample` per counted thread.
pub trait SampleSource {
    fn read_task_samples(&mut self, into: &mut Vec<TaskSample>) -> io::Result<()>;
}

/// Open perf fds for every counted thread; dropping it closes them.
#[derive(Debug)]
pub struct OpenedEventSet {
    tasks: Vec<TaskEvents>,
}

impl SampleSource for OpenedEventSet {
    fn read_task_samples(&mut self, into: &mut Vec<TaskSample>) -> io::Result<()> {
        into.clear();
        let mut raw = [Default::default(); crate::reading::MAX_CORE_PMUS];
        for task in &self.tasks {
            for (slot, descriptor) in raw.iter_mut().zip(&task.descriptors) {
                *slot = descriptor.read_sample()?;
            }
            into.push(TaskSample::from_samples(&raw[..task.descriptors.len()]));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CounterTarget {
    CurrentThread,
    Process {
        process: TaskId,
        inherit: InheritMode,
    },
}

pub fn detect_system_pmus() -> CorePmuSet {
    detect_core_pmus(Path::new(EVENT_SOURCE_DEVICES))
}

/// Opens the fds for a target; the thread target counts only the calling thread.
fn open_event_set(
    target: CounterTarget,
    pmus: &CorePmuSet,
) -> Result<OpenedEventSet, TaskSetError> {
    let tasks = match target {
        CounterTarget::CurrentThread => {
            let task = TaskId::read_current_thread();
            let descriptors = pmus
                .list_pmus()
                .iter()
                .map(|&pmu| {
                    crate::event::open_instruction_event(&EventRequest {
                        task,
                        pmu,
                        inherit: InheritMode::Disabled,
                    })
                })
                .collect::<Result<Vec<_>, _>>()
                .map_err(TaskSetError::OpenFailed)?;
            vec![TaskEvents { task, descriptors }]
        }
        CounterTarget::Process { process, inherit } => {
            let mut opener = PerfEventOpener { pmus, inherit };
            open_stable_task_set(process, &mut ProcTaskLister, &mut opener)?
        }
    };
    Ok(OpenedEventSet { tasks })
}

/// Why `InstructionCounter::new` failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CounterOpenFailure {
    pub reason: UnavailableReason,
    pub errno: Option<i32>,
    pub paranoid: Option<i32>,
    pub unstable: bool,
}

fn extract_errno(error: TaskSetError) -> i32 {
    match error {
        TaskSetError::OpenFailed(failure) => failure.errno,
        TaskSetError::ListFailed { errno } => errno,
        TaskSetError::NoSuchProcess => libc::ESRCH,
        TaskSetError::UnstableTaskSet => libc::EAGAIN,
    }
}

fn classify_open_error(error: TaskSetError, target: CounterTarget) -> CounterOpenFailure {
    let errno = extract_errno(error);
    let context = ProbeContext {
        errno: Some(errno),
        paranoid: read_paranoid_level(),
        seccomp_mode: read_seccomp_mode(),
        foreign_target: target_is_foreign(target),
        ..ProbeContext::default()
    };
    let unstable = error == TaskSetError::UnstableTaskSet;
    CounterOpenFailure {
        reason: if unstable {
            UnavailableReason::UnknownFailure
        } else {
            classify_probe_outcome(&context).unwrap_or(UnavailableReason::UnknownFailure)
        },
        errno: Some(errno),
        paranoid: context.paranoid,
        unstable,
    }
}

fn target_is_foreign(target: CounterTarget) -> bool {
    match target {
        CounterTarget::CurrentThread => false,
        CounterTarget::Process { process, .. } => process != TaskId::read_current_process(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CounterPhase {
    Idle,
    Running,
    Stopped { final_delta: SummedSample },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CounterStateError {
    NotStarted,
    WrongThread { owner: TaskId, caller: TaskId },
    ReadFailed { errno: i32 },
    ArithmeticFailed(SampleArithmeticError),
}

/// start/read/stop over a sample source, reusing its buffers between reads.
pub struct CounterState<S> {
    source: S,
    phase: CounterPhase,
    owner_thread: Option<TaskId>,
    baseline: Vec<TaskSample>,
    current: Vec<TaskSample>,
    deltas: Vec<TaskSample>,
}

impl<S: SampleSource> CounterState<S> {
    /// `owner_thread` restricts every call to that thread (thread-scope counters).
    pub fn create_counter(source: S, owner_thread: Option<TaskId>) -> Self {
        Self {
            source,
            phase: CounterPhase::Idle,
            owner_thread,
            baseline: Vec::new(),
            current: Vec::new(),
            deltas: Vec::new(),
        }
    }

    pub fn read_phase(&self) -> CounterPhase {
        self.phase
    }

    /// Takes the baseline as the last step, so nothing after it is counted.
    pub fn start_counting(&mut self, caller: TaskId) -> Result<(), CounterStateError> {
        self.check_owner(caller)?;
        self.source
            .read_task_samples(&mut self.baseline)
            .map_err(convert_io_error)?;
        self.phase = CounterPhase::Running;
        Ok(())
    }

    /// Reads first, then does arithmetic, so the cost of the arithmetic isn't counted.
    pub fn read_delta(&mut self, caller: TaskId) -> Result<SummedSample, CounterStateError> {
        self.check_owner(caller)?;
        match self.phase {
            CounterPhase::Idle => Err(CounterStateError::NotStarted),
            CounterPhase::Stopped { final_delta } => Ok(final_delta),
            CounterPhase::Running => self.compute_running_delta(),
        }
    }

    pub fn stop_counting(&mut self, caller: TaskId) -> Result<SummedSample, CounterStateError> {
        let delta = self.read_delta(caller)?;
        self.phase = CounterPhase::Stopped { final_delta: delta };
        Ok(delta)
    }

    fn compute_running_delta(&mut self) -> Result<SummedSample, CounterStateError> {
        self.source
            .read_task_samples(&mut self.current)
            .map_err(convert_io_error)?;
        subtract_task_samples(&self.current, &self.baseline, &mut self.deltas)
            .map_err(CounterStateError::ArithmeticFailed)?;
        sum_task_samples(&self.deltas).map_err(CounterStateError::ArithmeticFailed)
    }

    fn check_owner(&self, caller: TaskId) -> Result<(), CounterStateError> {
        match self.owner_thread {
            Some(owner) if owner != caller => Err(CounterStateError::WrongThread { owner, caller }),
            _ => Ok(()),
        }
    }
}

fn convert_io_error(error: io::Error) -> CounterStateError {
    CounterStateError::ReadFailed {
        errno: error.raw_os_error().unwrap_or(0),
    }
}

/// A user-space instruction counter. Counting runs from `new`; dropping it closes the perf fds.
pub struct InstructionCounter {
    state: CounterState<OpenedEventSet>,
}

impl InstructionCounter {
    pub fn new(target: CounterTarget) -> Result<Self, CounterOpenFailure> {
        let owner = match target {
            CounterTarget::CurrentThread => Some(TaskId::read_current_thread()),
            CounterTarget::Process { .. } => None,
        };
        let pmus = detect_system_pmus();
        let events = open_event_set(target, &pmus).map_err(|error| {
            let failure = classify_open_error(error, target);
            debug!(scope = ?target, ?failure, "counter failed to open");
            failure
        })?;
        debug!(scope = ?target, threads = events.tasks.len(), hybrid = pmus.is_hybrid(), "counter opened");
        Ok(Self {
            state: CounterState::create_counter(events, owner),
        })
    }

    pub fn start(&mut self) -> Result<(), CounterStateError> {
        self.state.start_counting(TaskId::read_current_thread())
    }

    pub fn read(&mut self) -> Result<SummedSample, CounterStateError> {
        self.state.read_delta(TaskId::read_current_thread())
    }

    pub fn stop(&mut self) -> Result<SummedSample, CounterStateError> {
        self.state.stop_counting(TaskId::read_current_thread())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reading::RawSample;
    use proptest::prelude::*;

    /// One thread whose count grows by a fixed step on every read.
    struct SteppingSource {
        total: u64,
        step: u64,
    }

    impl SampleSource for SteppingSource {
        fn read_task_samples(&mut self, into: &mut Vec<TaskSample>) -> io::Result<()> {
            self.total += self.step;
            into.clear();
            into.push(TaskSample::from_samples(&[RawSample {
                value: self.total,
                time_enabled: self.total,
                time_running: self.total,
            }]));
            Ok(())
        }
    }

    #[derive(Clone, Copy, Debug)]
    enum CounterOperation {
        Start,
        Read,
        Stop,
        ReadFromOtherThread,
    }

    fn operation_strategy() -> impl Strategy<Value = CounterOperation> {
        prop_oneof![
            3 => Just(CounterOperation::Start),
            4 => Just(CounterOperation::Read),
            2 => Just(CounterOperation::Stop),
            1 => Just(CounterOperation::ReadFromOtherThread),
        ]
    }

    /// Reference model: what each operation must return.
    #[derive(Default)]
    struct CounterModel {
        total: u64,
        baseline: Option<u64>,
        frozen: Option<u64>,
    }

    const OWNER: TaskId = TaskId(7);
    const STRANGER: TaskId = TaskId(8);

    proptest! {
        #[test]
        fn matches_the_reference_model(step in 1u64..1000, operations in prop::collection::vec(operation_strategy(), 0..60)) {
            let mut counter = CounterState::create_counter(SteppingSource { total: 0, step }, Some(OWNER));
            let mut model = CounterModel::default();
            for operation in operations {
                match operation {
                    CounterOperation::Start => {
                        prop_assert_eq!(counter.start_counting(OWNER), Ok(()));
                        model.total += step;
                        model.baseline = Some(model.total);
                        model.frozen = None;
                    }
                    CounterOperation::Read | CounterOperation::Stop => {
                        let result = if matches!(operation, CounterOperation::Read) {
                            counter.read_delta(OWNER)
                        } else {
                            counter.stop_counting(OWNER)
                        };
                        if let Some(frozen) = model.frozen {
                            prop_assert_eq!(result.map(|r| r.instructions), Ok(frozen));
                        } else if let Some(baseline) = model.baseline {
                            model.total += step;
                            let expected = model.total - baseline;
                            let reading = result.unwrap();
                            prop_assert_eq!(reading.instructions, expected);
                            prop_assert!(!reading.multiplexed);
                            if matches!(operation, CounterOperation::Stop) {
                                model.frozen = Some(expected);
                            }
                        } else {
                            prop_assert_eq!(result, Err(CounterStateError::NotStarted));
                        }
                    }
                    CounterOperation::ReadFromOtherThread => {
                        prop_assert_eq!(
                            counter.read_delta(STRANGER),
                            Err(CounterStateError::WrongThread { owner: OWNER, caller: STRANGER })
                        );
                    }
                }
            }
        }
    }
}
