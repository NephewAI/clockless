//! `InstructionCounter`'s start, read and stop, over a fake sample source, checked against a
//! reference model.

use std::{thread, time::Duration};

use instruction_counter_core::{
    CounterError, CounterResult, InstructionCounter, RawSample, SampleSource, TaskId,
};
use proptest::{collection::vec, prelude::*, property_test};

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
/// A `SteppingSource` whose read number `fail_on` fails before filling `into`, like a failed `read()`.
struct FailingSource {
    inner: SteppingSource,
    reads: usize,
    fail_on: usize,
}

impl SampleSource for FailingSource {
    fn read_thread_samples(&mut self, into: &mut Vec<RawSample>) -> CounterResult<()> {
        self.reads += 1;
        if self.reads == self.fail_on {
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
    let source = SteppingSource { total: 0, step };
    let mut counter = InstructionCounter::from_source(source, Some(TaskId::read_current_thread()));
    let mut model = CounterModel::default();

    for operation in operations {
        match operation {
            CounterOperation::Start => {
                counter.start()?;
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
                    (None, Some(baseline)) => {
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
        fail_on: 2,
    };
    let mut counter = InstructionCounter::from_source(source, None);

    counter.start()?;
    assert!(counter.start().is_err());
    assert_eq!(counter.read()?.instructions, 10);
    Ok(())
}
