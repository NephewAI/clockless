//! `InstructionCounter`'s start, read and stop, over a fake sample source whose reads may fail,
//! checked against a reference model.

use std::{collections::BTreeSet, thread, time::Duration};

use instruction_counter_core::{
    CounterError, CounterResult, InstructionCounter, RawSample, SampleSource, TaskId,
};
use proptest::{
    collection::{btree_set, vec},
    prelude::*,
    property_test,
};

/// # Stepping Source
///
/// One thread whose count grows by `step` on every read.
struct SteppingSource {
    total: u64,
    step: u64,
}

impl SampleSource for SteppingSource {
    fn read_thread_samples(&mut self, into: &mut Vec<RawSample>) -> CounterResult<()> {
        self.total += self.step;
        into.clear();
        into.push(RawSample {
            value: self.total,
            time_enabled: Duration::from_nanos(self.total),
            time_running: Duration::from_nanos(self.total),
        });
        Ok(())
    }
}

/// # Failing Source
///
/// A `SteppingSource` whose reads numbered in `failing` (from 1) fail before filling `into`, like a
/// failed `read()`.
struct FailingSource {
    inner: SteppingSource,
    reads: usize,
    failing: BTreeSet<usize>,
}

impl SampleSource for FailingSource {
    fn read_thread_samples(&mut self, into: &mut Vec<RawSample>) -> CounterResult<()> {
        self.reads += 1;
        if self.failing.contains(&self.reads) {
            into.clear();
            return Err(CounterError::CounterReadFailed(
                std::io::Error::from_raw_os_error(libc::EIO),
            ));
        }
        self.inner.read_thread_samples(into)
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
    reads: usize,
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
    #[strategy = btree_set(1usize..60, 0..12)] failing: BTreeSet<usize>,
) {
    let source = FailingSource {
        inner: SteppingSource { total: 0, step },
        reads: 0,
        failing: failing.clone(),
    };
    let mut counter = InstructionCounter::from_source(source, Some(TaskId::read_current_thread()));
    let mut model = CounterModel::default();

    for operation in operations {
        match operation {
            CounterOperation::Start => {
                model.reads += 1;
                let result = counter.start();
                if failing.contains(&model.reads) {
                    prop_assert!(matches!(result, Err(CounterError::CounterReadFailed(_))));
                    continue;
                }
                result?;
                model.total += step;
                model.baseline = Some(model.total);
                model.frozen = None;
            }
            CounterOperation::Read | CounterOperation::Stop => {
                let stopping = matches!(operation, CounterOperation::Stop);
                let result = if stopping {
                    counter.stop()
                } else {
                    counter.read()
                };

                match (model.frozen, model.baseline) {
                    (Some(frozen), _) => prop_assert_eq!(result?.instructions, frozen),
                    (None, Some(_)) if failing.contains(&(model.reads + 1)) => {
                        model.reads += 1;
                        prop_assert!(matches!(result, Err(CounterError::CounterReadFailed(_))));
                    }
                    (None, Some(baseline)) => {
                        model.reads += 1;
                        model.total += step;
                        let reading = result?;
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
                let rejected = thread::scope(|scope| {
                    scope
                        .spawn(|| matches!(counter.read(), Err(CounterError::WrongThread { .. })))
                        .join()
                        .unwrap_or(false)
                });
                prop_assert!(rejected, "a read from another thread was allowed");
            }
        }
    }
}

/// A restart whose read fails leaves the counter running from its previous baseline.
#[test]
fn keeps_the_previous_baseline_when_a_restart_fails() -> CounterResult<()> {
    let source = FailingSource {
        inner: SteppingSource { total: 0, step: 10 },
        reads: 0,
        failing: BTreeSet::from([2]),
    };
    let mut counter = InstructionCounter::from_source(source, None);

    counter.start()?;
    assert!(counter.start().is_err());
    assert_eq!(counter.read()?.instructions, 10);
    Ok(())
}
