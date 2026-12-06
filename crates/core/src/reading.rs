/// Largest PMU count per thread (two on hybrid CPUs).
pub const MAX_CORE_PMUS: usize = 2;

/// Largest integer a JS number holds exactly.
pub const MAX_SAFE_NUMBER: u64 = 1 << 53;

/// One perf fd's `read()` with `TOTAL_TIME_ENABLED | TOTAL_TIME_RUNNING`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RawSample {
    pub value: u64,
    pub time_enabled: u64,
    pub time_running: u64,
}

/// All PMU samples for one thread (and its inherited children).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TaskSample {
    samples: [RawSample; MAX_CORE_PMUS],
    pmu_count: usize,
}

impl TaskSample {
    /// Panics if more than `MAX_CORE_PMUS` samples are given.
    pub fn from_samples(samples: &[RawSample]) -> Self {
        assert!(samples.len() <= MAX_CORE_PMUS, "too many PMU samples");
        let mut task = Self {
            pmu_count: samples.len(),
            ..Self::default()
        };
        task.samples[..samples.len()].copy_from_slice(samples);
        task
    }

    pub fn list_samples(&self) -> &[RawSample] {
        &self.samples[..self.pmu_count]
    }
}

/// Counts summed over every thread of a counter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SummedSample {
    pub instructions: u64,
    pub time_enabled: u64,
    pub time_running: u64,
    pub multiplexed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleArithmeticError {
    Overflow,
    Underflow,
    LengthMismatch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrecisionLossError {
    pub value: u64,
}

/// True when the thread's PMUs together ran for less (or more) time than it was enabled.
pub fn detect_multiplexing(task: &TaskSample) -> bool {
    let enabled = read_task_enabled(task);
    match sum_task_running(task) {
        Some(running) => running != enabled,
        None => true,
    }
}

fn read_task_enabled(task: &TaskSample) -> u64 {
    task.list_samples()
        .iter()
        .map(|sample| sample.time_enabled)
        .max()
        .unwrap_or(0)
}

fn sum_task_running(task: &TaskSample) -> Option<u64> {
    task.list_samples()
        .iter()
        .try_fold(0u64, |total, sample| total.checked_add(sample.time_running))
}

fn sum_task_values(task: &TaskSample) -> Option<u64> {
    task.list_samples()
        .iter()
        .try_fold(0u64, |total, sample| total.checked_add(sample.value))
}

/// Sums threads; enabled time is the per-thread maximum, running time the per-thread total.
pub fn sum_task_samples(tasks: &[TaskSample]) -> Result<SummedSample, SampleArithmeticError> {
    let mut summed = SummedSample::default();
    for task in tasks {
        let values = sum_task_values(task).ok_or(SampleArithmeticError::Overflow)?;
        let running = sum_task_running(task).ok_or(SampleArithmeticError::Overflow)?;
        summed.instructions = add_checked(summed.instructions, values)?;
        summed.time_enabled = add_checked(summed.time_enabled, read_task_enabled(task))?;
        summed.time_running = add_checked(summed.time_running, running)?;
        summed.multiplexed |= detect_multiplexing(task);
    }
    Ok(summed)
}

fn add_checked(left: u64, right: u64) -> Result<u64, SampleArithmeticError> {
    left.checked_add(right)
        .ok_or(SampleArithmeticError::Overflow)
}

/// Writes `current - baseline` per thread and PMU into `deltas`.
pub fn subtract_task_samples(
    current: &[TaskSample],
    baseline: &[TaskSample],
    deltas: &mut Vec<TaskSample>,
) -> Result<(), SampleArithmeticError> {
    if current.len() != baseline.len() {
        return Err(SampleArithmeticError::LengthMismatch);
    }
    deltas.clear();
    for (now, before) in current.iter().zip(baseline) {
        deltas.push(subtract_task_sample(now, before)?);
    }
    Ok(())
}

fn subtract_task_sample(
    now: &TaskSample,
    before: &TaskSample,
) -> Result<TaskSample, SampleArithmeticError> {
    if now.pmu_count != before.pmu_count {
        return Err(SampleArithmeticError::LengthMismatch);
    }
    let mut delta = *now;
    for (slot, previous) in delta.samples[..now.pmu_count]
        .iter_mut()
        .zip(before.list_samples())
    {
        *slot = subtract_raw_sample(slot, previous)?;
    }
    Ok(delta)
}

fn subtract_raw_sample(
    now: &RawSample,
    before: &RawSample,
) -> Result<RawSample, SampleArithmeticError> {
    let subtract = |a: u64, b: u64| a.checked_sub(b).ok_or(SampleArithmeticError::Underflow);
    Ok(RawSample {
        value: subtract(now.value, before.value)?,
        time_enabled: subtract(now.time_enabled, before.time_enabled)?,
        time_running: subtract(now.time_running, before.time_running)?,
    })
}

/// Converts to f64 only when the value is exact as a JS number.
pub fn convert_to_safe_number(value: u64) -> Result<f64, PrecisionLossError> {
    if value > MAX_SAFE_NUMBER {
        Err(PrecisionLossError { value })
    } else {
        Ok(value as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn clean_sample() -> impl Strategy<Value = RawSample> {
        (0u64..1 << 40, 0u64..1 << 40).prop_map(|(value, time)| RawSample {
            value,
            time_enabled: time,
            time_running: time,
        })
    }

    fn any_sample() -> impl Strategy<Value = RawSample> {
        (0u64..1 << 40, 0u64..1 << 40, 0u64..1 << 40).prop_map(|(value, enabled, running)| {
            RawSample {
                value,
                time_enabled: enabled,
                time_running: running,
            }
        })
    }

    fn any_task() -> impl Strategy<Value = TaskSample> {
        prop::collection::vec(any_sample(), 1..=MAX_CORE_PMUS)
            .prop_map(|samples| TaskSample::from_samples(&samples))
    }

    fn generic_task() -> impl Strategy<Value = TaskSample> {
        any_sample().prop_map(|sample| TaskSample::from_samples(&[sample]))
    }

    fn add_raw_sample(left: &RawSample, right: &RawSample) -> RawSample {
        RawSample {
            value: left.value + right.value,
            time_enabled: left.time_enabled + right.time_enabled,
            time_running: left.time_running + right.time_running,
        }
    }

    fn add_task_sample(left: &TaskSample, right: &TaskSample) -> TaskSample {
        let samples: Vec<RawSample> = left
            .list_samples()
            .iter()
            .zip(right.list_samples())
            .map(|(a, b)| add_raw_sample(a, b))
            .collect();
        TaskSample::from_samples(&samples)
    }

    /// Three monotone snapshots a <= b <= c of the same task layout.
    fn monotone_snapshots()
    -> impl Strategy<Value = (Vec<TaskSample>, Vec<TaskSample>, Vec<TaskSample>)> {
        (1usize..=MAX_CORE_PMUS)
            .prop_flat_map(|pmus| {
                let task = move || {
                    prop::collection::vec(any_sample(), pmus)
                        .prop_map(|samples| TaskSample::from_samples(&samples))
                };
                (
                    prop::collection::vec(task(), 0..8),
                    prop::collection::vec(task(), 8),
                    prop::collection::vec(task(), 8),
                )
            })
            .prop_map(|(base, step_one, step_two)| {
                let a = base.clone();
                let b: Vec<TaskSample> = a
                    .iter()
                    .zip(&step_one)
                    .map(|(x, y)| add_task_sample(x, y))
                    .collect();
                let c: Vec<TaskSample> = b
                    .iter()
                    .zip(&step_two)
                    .map(|(x, y)| add_task_sample(x, y))
                    .collect();
                (a, b, c)
            })
    }

    proptest! {
        #[test]
        fn sums_independently_of_order(mut tasks in prop::collection::vec(any_task(), 0..16), seed in any::<u64>()) {
            let forward = sum_task_samples(&tasks).unwrap();
            let len = tasks.len().max(1);
            tasks.rotate_left((seed as usize) % len);
            tasks.reverse();
            prop_assert_eq!(forward, sum_task_samples(&tasks).unwrap());
        }

        #[test]
        fn sums_each_field_as_the_per_task_total(tasks in prop::collection::vec(any_task(), 0..16)) {
            let summed = sum_task_samples(&tasks).unwrap();
            let values: u64 = tasks.iter().flat_map(|t| t.list_samples()).map(|s| s.value).sum();
            let running: u64 = tasks.iter().flat_map(|t| t.list_samples()).map(|s| s.time_running).sum();
            let enabled: u64 = tasks.iter().map(read_task_enabled).sum();
            prop_assert_eq!(summed.instructions, values);
            prop_assert_eq!(summed.time_running, running);
            prop_assert_eq!(summed.time_enabled, enabled);
        }

        #[test]
        fn never_decreases_when_adding_a_task(tasks in prop::collection::vec(any_task(), 0..16), extra in any_task()) {
            let before = sum_task_samples(&tasks).unwrap();
            let mut more = tasks.clone();
            more.push(extra);
            let after = sum_task_samples(&more).unwrap();
            prop_assert!(after.instructions >= before.instructions);
            prop_assert!(after.time_enabled >= before.time_enabled);
            prop_assert!(after.time_running >= before.time_running);
            prop_assert!(after.multiplexed || !before.multiplexed);
        }

        #[test]
        fn reports_overflow_instead_of_wrapping(value in 1u64..=u64::MAX) {
            let huge = TaskSample::from_samples(&[RawSample { value: u64::MAX, time_enabled: 0, time_running: 0 }]);
            let small = TaskSample::from_samples(&[RawSample { value, time_enabled: 0, time_running: 0 }]);
            prop_assert_eq!(sum_task_samples(&[huge, small]), Err(SampleArithmeticError::Overflow));
        }

        #[test]
        fn flags_summed_multiplexing_iff_a_task_is_multiplexed(tasks in prop::collection::vec(any_task(), 0..16)) {
            let summed = sum_task_samples(&tasks).unwrap();
            prop_assert_eq!(summed.multiplexed, tasks.iter().any(detect_multiplexing));
        }

        #[test]
        fn flags_generic_multiplexing_iff_running_differs(task in generic_task()) {
            let sample = task.list_samples()[0];
            prop_assert_eq!(detect_multiplexing(&task), sample.time_running != sample.time_enabled);
        }

        #[test]
        fn flags_hybrid_multiplexing_iff_running_sum_differs(enabled in 0u64..1 << 40, core_share in 0u64..1 << 40, slack in 0u64..1 << 20, values in (any::<u32>(), any::<u32>())) {
            let core = core_share.min(enabled);
            let atom = enabled - core + slack;
            let task = TaskSample::from_samples(&[
                RawSample { value: values.0.into(), time_enabled: enabled, time_running: core },
                RawSample { value: values.1.into(), time_enabled: enabled, time_running: atom },
            ]);
            prop_assert_eq!(detect_multiplexing(&task), slack != 0);
        }

        #[test]
        fn keeps_clean_samples_unflagged(samples in prop::collection::vec(clean_sample(), 1..16)) {
            let tasks: Vec<TaskSample> = samples.iter().map(|s| TaskSample::from_samples(&[*s])).collect();
            let summed = sum_task_samples(&tasks).unwrap();
            prop_assert!(!summed.multiplexed);
            prop_assert_eq!(summed.time_enabled, summed.time_running);
        }

        #[test]
        fn subtracts_additively((a, b, c) in monotone_snapshots()) {
            let mut ab = Vec::new();
            let mut bc = Vec::new();
            let mut ac = Vec::new();
            subtract_task_samples(&b, &a, &mut ab).unwrap();
            subtract_task_samples(&c, &b, &mut bc).unwrap();
            subtract_task_samples(&c, &a, &mut ac).unwrap();
            let joined: Vec<TaskSample> = ab.iter().zip(&bc).map(|(x, y)| add_task_sample(x, y)).collect();
            prop_assert_eq!(&ac, &joined);
            prop_assert_eq!(
                sum_task_samples(&ac).unwrap().instructions,
                sum_task_samples(&ab).unwrap().instructions + sum_task_samples(&bc).unwrap().instructions
            );
        }

        #[test]
        fn rejects_non_monotone_snapshots((a, b, _c) in monotone_snapshots()) {
            let changed = a.iter().zip(&b).any(|(x, y)| x != y);
            let mut out = Vec::new();
            let result = subtract_task_samples(&a, &b, &mut out);
            if changed {
                prop_assert_eq!(result, Err(SampleArithmeticError::Underflow));
            } else {
                prop_assert!(result.is_ok());
            }
        }

        #[test]
        fn rejects_mismatched_lengths(tasks in prop::collection::vec(any_task(), 1..8)) {
            let mut out = Vec::new();
            prop_assert_eq!(
                subtract_task_samples(&tasks, &tasks[1..], &mut out),
                Err(SampleArithmeticError::LengthMismatch)
            );
        }

        #[test]
        fn converts_exactly_up_to_two_pow_53(value in any::<u64>()) {
            match convert_to_safe_number(value) {
                Ok(number) => {
                    prop_assert!(value <= MAX_SAFE_NUMBER);
                    prop_assert_eq!(number as u64, value);
                }
                Err(error) => {
                    prop_assert!(value > MAX_SAFE_NUMBER);
                    prop_assert_eq!(error.value, value);
                }
            }
        }
    }

    #[test]
    fn converts_the_boundary_values() {
        assert_eq!(
            convert_to_safe_number(MAX_SAFE_NUMBER),
            Ok(MAX_SAFE_NUMBER as f64)
        );
        assert!(convert_to_safe_number(MAX_SAFE_NUMBER + 1).is_err());
    }
}
