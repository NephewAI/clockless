//! Properties of the sample arithmetic: subtracting baselines, summing threads, multiplexing.

use std::time::Duration;

use eyre::Result;
use instruction_counter_core::{
    CounterError, MAX_CORE_PMUS, MAX_SAFE_NUMBER, RawSample, SummedSample, TaskSample,
    convert_to_safe_number,
};
use proptest::{collection::vec, prelude::*, property_test};

fn any_raw_sample() -> impl Strategy<Value = RawSample> {
    (0u64..1 << 40, 0u64..1 << 40, 0u64..1 << 40).prop_map(|(value, time_enabled, time_running)| {
        RawSample {
            value,
            time_enabled: Duration::from_nanos(time_enabled),
            time_running: Duration::from_nanos(time_running),
        }
    })
}

fn clean_raw_sample() -> impl Strategy<Value = RawSample> {
    (0u64..1 << 40, 0u64..1 << 40).prop_map(|(value, time)| RawSample {
        value,
        time_enabled: Duration::from_nanos(time),
        time_running: Duration::from_nanos(time),
    })
}

fn any_task_sample() -> impl Strategy<Value = TaskSample> {
    vec(any_raw_sample(), 1..=MAX_CORE_PMUS).prop_map(|samples| TaskSample::from_samples(&samples))
}

fn any_task_samples() -> impl Strategy<Value = Vec<TaskSample>> {
    vec(any_task_sample(), 0..16)
}

fn add_task_samples(left: &TaskSample, right: &TaskSample) -> TaskSample {
    let samples: Vec<RawSample> = left
        .list_samples()
        .iter()
        .zip(right.list_samples())
        .map(|(a, b)| RawSample {
            value: a.value + b.value,
            time_enabled: a.time_enabled + b.time_enabled,
            time_running: a.time_running + b.time_running,
        })
        .collect();
    TaskSample::from_samples(&samples)
}

/// Three snapshots of the same threads where each only grows: `a <= b <= c`.
fn growing_snapshots() -> impl Strategy<Value = [Vec<TaskSample>; 3]> {
    (1usize..=MAX_CORE_PMUS)
        .prop_flat_map(|pmus| {
            let task = move || {
                vec(any_raw_sample(), pmus).prop_map(|samples| TaskSample::from_samples(&samples))
            };
            (vec(task(), 0..8), vec(task(), 8), vec(task(), 8))
        })
        .prop_map(|(start, first_step, second_step)| {
            let middle: Vec<_> = start
                .iter()
                .zip(&first_step)
                .map(|(a, b)| add_task_samples(a, b))
                .collect();
            let end: Vec<_> = middle
                .iter()
                .zip(&second_step)
                .map(|(a, b)| add_task_samples(a, b))
                .collect();
            [start, middle, end]
        })
}

#[property_test]
fn sums_the_same_in_any_order(
    #[strategy = any_task_samples()] mut tasks: Vec<TaskSample>,
    rotation: usize,
) {
    let forward = SummedSample::sum_tasks(&tasks)?;
    let len = tasks.len().max(1);
    tasks.rotate_left(rotation % len);
    tasks.reverse();
    prop_assert_eq!(forward, SummedSample::sum_tasks(&tasks)?);
}

#[property_test]
fn sums_each_field_across_threads(#[strategy = any_task_samples()] tasks: Vec<TaskSample>) {
    let summed = SummedSample::sum_tasks(&tasks)?;
    let samples = || tasks.iter().flat_map(TaskSample::list_samples);

    prop_assert_eq!(summed.instructions, samples().map(|s| s.value).sum::<u64>());
    prop_assert_eq!(
        summed.time_running,
        samples().map(|s| s.time_running).sum::<Duration>()
    );
    prop_assert_eq!(
        summed.time_enabled,
        tasks
            .iter()
            .map(TaskSample::read_enabled_time)
            .sum::<Duration>()
    );
}

#[property_test]
fn never_shrinks_when_a_thread_is_added(
    #[strategy = any_task_samples()] tasks: Vec<TaskSample>,
    #[strategy = any_task_sample()] extra: TaskSample,
) {
    let before = SummedSample::sum_tasks(&tasks)?;
    let after = SummedSample::sum_tasks(&[tasks, vec![extra]].concat())?;

    prop_assert!(after.instructions >= before.instructions);
    prop_assert!(after.time_enabled >= before.time_enabled);
    prop_assert!(after.time_running >= before.time_running);
    prop_assert!(after.multiplexed || !before.multiplexed);
}

#[property_test]
fn reports_overflow_instead_of_wrapping(#[strategy = 1u64..] value: u64) {
    let huge = TaskSample::from_samples(&[RawSample {
        value: u64::MAX,
        ..RawSample::default()
    }]);
    let small = TaskSample::from_samples(&[RawSample {
        value,
        ..RawSample::default()
    }]);

    prop_assert!(matches!(
        SummedSample::sum_tasks(&[huge, small]),
        Err(CounterError::SampleOverflow)
    ));
}

#[property_test]
fn flags_the_sum_when_any_thread_is_multiplexed(
    #[strategy = any_task_samples()] tasks: Vec<TaskSample>,
) {
    let summed = SummedSample::sum_tasks(&tasks)?;
    prop_assert_eq!(
        summed.multiplexed,
        tasks.iter().any(TaskSample::is_multiplexed)
    );
}

#[property_test]
fn flags_a_generic_thread_when_running_differs_from_enabled(
    #[strategy = any_raw_sample()] sample: RawSample,
) {
    let task = TaskSample::from_samples(&[sample]);
    prop_assert_eq!(
        task.is_multiplexed(),
        sample.time_running != sample.time_enabled
    );
}

#[property_test]
fn flags_a_hybrid_thread_when_core_types_dont_cover_enabled_time(
    #[strategy = 0u64..1 << 40] enabled: u64,
    #[strategy = 0u64..1 << 40] core_share: u64,
    #[strategy = 0u64..1 << 20] slack: u64,
) {
    let on_core = core_share.min(enabled);
    let task = TaskSample::from_samples(&[
        RawSample {
            value: 1,
            time_enabled: Duration::from_nanos(enabled),
            time_running: Duration::from_nanos(on_core),
        },
        RawSample {
            value: 1,
            time_enabled: Duration::from_nanos(enabled),
            time_running: Duration::from_nanos(enabled - on_core + slack),
        },
    ]);
    prop_assert_eq!(task.is_multiplexed(), slack != 0);
}

#[property_test]
fn leaves_clean_samples_unflagged(
    #[strategy = vec(clean_raw_sample(), 1..16)] samples: Vec<RawSample>,
) {
    let tasks: Vec<_> = samples
        .iter()
        .map(|sample| TaskSample::from_samples(&[*sample]))
        .collect();
    let summed = SummedSample::sum_tasks(&tasks)?;

    prop_assert!(!summed.multiplexed);
    prop_assert_eq!(summed.time_enabled, summed.time_running);
}

#[property_test]
fn subtracts_additively(#[strategy = growing_snapshots()] snapshots: [Vec<TaskSample>; 3]) {
    let [start, middle, end] = snapshots;
    let delta = |later: &[TaskSample], earlier: &[TaskSample]| {
        let mut deltas = Vec::new();
        TaskSample::subtract_every_task(later, earlier, &mut deltas).map(|()| deltas)
    };

    let whole = delta(&end, &start)?;
    let joined: Vec<_> = delta(&middle, &start)?
        .iter()
        .zip(&delta(&end, &middle)?)
        .map(|(a, b)| add_task_samples(a, b))
        .collect();
    prop_assert_eq!(whole, joined);
}

#[property_test]
fn rejects_a_baseline_from_the_future(
    #[strategy = growing_snapshots()] snapshots: [Vec<TaskSample>; 3],
) {
    let [start, middle, _] = snapshots;
    let mut deltas = Vec::new();
    let result = TaskSample::subtract_every_task(&start, &middle, &mut deltas);

    if start == middle {
        prop_assert!(result.is_ok());
    } else {
        prop_assert!(matches!(result, Err(CounterError::SampleWentBackwards)));
    }
}

#[property_test]
fn rejects_readings_of_different_threads(
    #[strategy = vec(any_task_sample(), 1..8)] tasks: Vec<TaskSample>,
) {
    let mut deltas = Vec::new();
    prop_assert!(matches!(
        TaskSample::subtract_every_task(&tasks, &tasks[1..], &mut deltas),
        Err(CounterError::SampleShapeMismatch)
    ));
}

#[property_test]
fn converts_exactly_up_to_two_to_the_53(value: u64) {
    match convert_to_safe_number(value) {
        Ok(number) => {
            prop_assert!(u128::from(value) <= MAX_SAFE_NUMBER);
            prop_assert_eq!(number as u64, value);
        }
        Err(CounterError::PrecisionLoss(lost)) => {
            prop_assert!(u128::from(value) > MAX_SAFE_NUMBER);
            prop_assert_eq!(lost, u128::from(value));
        }
        Err(other) => prop_assert!(false, "unexpected error {other}"),
    }
}

#[test]
fn converts_the_boundary_values() -> Result<()> {
    assert_eq!(
        convert_to_safe_number(MAX_SAFE_NUMBER)?,
        MAX_SAFE_NUMBER as f64
    );
    assert!(convert_to_safe_number(MAX_SAFE_NUMBER + 1).is_err());
    Ok(())
}
