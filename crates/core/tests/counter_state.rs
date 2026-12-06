//! The start, read and stop state machine, checked against a reference model.

use instruction_counter_core::{
    CounterError, CounterResult, TaskId,
    counter::{CounterState, SampleSource},
    sample::{RawSample, TaskSample},
};
use proptest::{collection::vec, prelude::*, property_test};

const OWNER: TaskId = TaskId(7);
const STRANGER: TaskId = TaskId(8);

/// # Stepping Source
///
/// One thread whose count grows by `step` on every read.
struct SteppingSource {
    total: u64,
    step: u64,
}

impl SampleSource for SteppingSource {
    fn read_task_samples(&mut self, into: &mut Vec<TaskSample>) -> CounterResult<()> {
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

/// # Counter Operation
///
/// A call made on the counter.
#[derive(Clone, Copy, Debug)]
enum CounterOperation {
    Start,
    Read,
    Stop,
    ReadFromOtherThread,
}

/// # Counter Model
///
/// What each call must return.
#[derive(Default)]
struct CounterModel {
    total: u64,
    baseline: Option<u64>,
    frozen: Option<u64>,
}

fn any_operation() -> impl Strategy<Value = CounterOperation> {
    prop_oneof![
        3 => Just(CounterOperation::Start),
        4 => Just(CounterOperation::Read),
        2 => Just(CounterOperation::Stop),
        1 => Just(CounterOperation::ReadFromOtherThread),
    ]
}

#[property_test]
fn matches_the_reference_model(
    #[strategy = 1u64..1000] step: u64,
    #[strategy = vec(any_operation(), 0..60)] operations: Vec<CounterOperation>,
) {
    let mut counter = CounterState::create(SteppingSource { total: 0, step }, Some(OWNER));
    let mut model = CounterModel::default();

    for operation in operations {
        match operation {
            CounterOperation::Start => {
                counter.start_counting(OWNER).unwrap();
                model.total += step;
                model.baseline = Some(model.total);
                model.frozen = None;
            }
            CounterOperation::Read | CounterOperation::Stop => {
                let stopping = matches!(operation, CounterOperation::Stop);
                let result = if stopping {
                    counter.stop_counting(OWNER)
                } else {
                    counter.read_delta(OWNER)
                };

                match (model.frozen, model.baseline) {
                    (Some(frozen), _) => prop_assert_eq!(result.unwrap().instructions, frozen),
                    (None, Some(baseline)) => {
                        model.total += step;
                        let reading = result.unwrap();
                        prop_assert_eq!(reading.instructions, model.total - baseline);
                        prop_assert!(!reading.multiplexed);
                        if stopping {
                            model.frozen = Some(reading.instructions);
                        }
                    }
                    (None, None) => prop_assert!(matches!(result, Err(CounterError::NotStarted))),
                }
            }
            CounterOperation::ReadFromOtherThread => {
                let rejected = matches!(
                    counter.read_delta(STRANGER),
                    Err(CounterError::WrongThread {
                        owner: OWNER,
                        caller: STRANGER
                    })
                );
                prop_assert!(rejected, "a read from another thread was allowed");
            }
        }
    }
}
