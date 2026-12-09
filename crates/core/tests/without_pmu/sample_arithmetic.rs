//! Properties of the sample arithmetic: merging PMUs, subtracting baselines, summing threads,
//! and spotting multiplexing.

use std::time::Duration;

use clockless_core::{
    CLOCK_SKEW_TOLERANCE, CounterError, MAX_SAFE_NUMBER, RawSample, SummedSample,
    convert_to_safe_number,
};
use eyre::Result;
use proptest::{collection::vec, prelude::*, property_test};

fn build_sample(value: u64, enabled: u64, running: u64) -> RawSample {
    RawSample {
        value,
        time_enabled: Duration::from_nanos(enabled),
        time_running: Duration::from_nanos(running),
    }
}

fn any_sample() -> impl Strategy<Value = RawSample> {
    (0u64..1 << 40, 0u64..1 << 40, 0u64..1 << 40)
        .prop_map(|(value, enabled, running)| build_sample(value, enabled, running))
}

fn clean_sample() -> impl Strategy<Value = RawSample> {
    (0u64..1 << 40, 0u64..1 << 40).prop_map(|(value, time)| build_sample(value, time, time))
}

fn tolerance_nanos() -> u64 {
    u64::try_from(CLOCK_SKEW_TOLERANCE.as_nanos()).unwrap_or(u64::MAX)
}

fn any_threads() -> impl Strategy<Value = Vec<RawSample>> {
    vec(any_sample(), 0..16)
}

fn add_samples(left: &RawSample, right: &RawSample) -> RawSample {
    RawSample {
        value: left.value + right.value,
        time_enabled: left.time_enabled + right.time_enabled,
        time_running: left.time_running + right.time_running,
    }
}

/// Three snapshots of the same threads where each only grows: `start <= middle <= end`.
fn growing_snapshots() -> impl Strategy<Value = [Vec<RawSample>; 3]> {
    (
        vec(any_sample(), 0..8),
        vec(any_sample(), 8),
        vec(any_sample(), 8),
    )
        .prop_map(|(start, first_step, second_step)| {
            let middle: Vec<_> = start
                .iter()
                .zip(&first_step)
                .map(|(a, b)| add_samples(a, b))
                .collect();
            let end: Vec<_> = middle
                .iter()
                .zip(&second_step)
                .map(|(a, b)| add_samples(a, b))
                .collect();
            [start, middle, end]
        })
}

#[property_test]
fn sums_the_same_in_any_order(
    #[strategy = any_threads()] mut threads: Vec<RawSample>,
    rotation: usize,
) {
    let forward = SummedSample::sum_threads(&threads)?;
    let len = threads.len().max(1);
    threads.rotate_left(rotation % len);
    threads.reverse();
    prop_assert_eq!(forward, SummedSample::sum_threads(&threads)?);
}

#[property_test]
fn sums_each_field_across_threads(#[strategy = any_threads()] threads: Vec<RawSample>) {
    let summed = SummedSample::sum_threads(&threads)?;
    prop_assert_eq!(
        summed.instructions,
        threads.iter().map(|s| s.value).sum::<u64>()
    );
    prop_assert_eq!(
        summed.time_enabled,
        threads.iter().map(|s| s.time_enabled).sum::<Duration>()
    );
    prop_assert_eq!(
        summed.time_running,
        threads.iter().map(|s| s.time_running).sum::<Duration>()
    );
}

#[property_test]
fn never_shrinks_when_a_thread_is_added(
    #[strategy = any_threads()] threads: Vec<RawSample>,
    #[strategy = any_sample()] extra: RawSample,
) {
    let before = SummedSample::sum_threads(&threads)?;
    let after = SummedSample::sum_threads(&[threads, vec![extra]].concat())?;

    prop_assert!(after.instructions >= before.instructions);
    prop_assert!(after.time_enabled >= before.time_enabled);
    prop_assert!(after.time_running >= before.time_running);
    prop_assert!(after.multiplexed || !before.multiplexed);
}

#[property_test]
fn reports_overflow_instead_of_wrapping(#[strategy = 1u64..] value: u64) {
    let huge = build_sample(u64::MAX, 0, 0);
    let small = build_sample(value, 0, 0);
    prop_assert!(matches!(
        SummedSample::sum_threads(&[huge, small]),
        Err(CounterError::SampleOverflow)
    ));
}

#[property_test]
fn flags_the_sum_when_any_thread_is_multiplexed(
    #[strategy = any_threads()] threads: Vec<RawSample>,
) {
    let summed = SummedSample::sum_threads(&threads)?;
    prop_assert_eq!(
        summed.multiplexed,
        threads.iter().any(RawSample::is_multiplexed)
    );
}

/// Multiplexing leaves a counter running for whole slices less than it was enabled. A gap within
/// the tolerance either way is the kernel's two clocks being read a moment apart.
#[property_test]
fn flags_a_thread_only_when_running_falls_short_of_enabled_past_the_tolerance(
    #[strategy = any_sample()] sample: RawSample,
) {
    prop_assert_eq!(
        sample.is_multiplexed(),
        sample.time_enabled.saturating_sub(sample.time_running) > CLOCK_SKEW_TOLERANCE
    );
}

#[test]
fn leaves_running_slightly_ahead_of_enabled_unflagged() {
    let skewed = RawSample {
        value: 232_192_492,
        time_enabled: Duration::from_nanos(52_283_049),
        time_running: Duration::from_nanos(52_292_607),
    };
    assert!(!skewed.is_multiplexed());
}

#[test]
fn flags_a_shortfall_only_past_the_tolerance() {
    let at = RawSample {
        value: 1,
        time_enabled: Duration::from_millis(50),
        time_running: Duration::from_millis(50) - CLOCK_SKEW_TOLERANCE,
    };
    let past = RawSample {
        time_running: at.time_running - Duration::from_nanos(1),
        ..at
    };
    assert!(!at.is_multiplexed());
    assert!(past.is_multiplexed());
}

#[property_test]
fn never_flags_running_ahead_of_enabled(
    #[strategy = 0u64..1 << 40] enabled: u64,
    #[strategy = 0u64..1 << 40] ahead: u64,
) {
    prop_assert!(!build_sample(1, enabled, enabled + ahead).is_multiplexed());
}

/// Skew is judged per thread, so many threads each within the tolerance never flag their sum.
#[property_test]
fn judges_skew_per_thread_rather_than_on_the_sum(
    #[strategy = vec((0u64..1 << 40, 0..=tolerance_nanos()), 1..64)] threads: Vec<(u64, u64)>,
) {
    let samples: Vec<RawSample> = threads
        .iter()
        .map(|&(running, shortfall)| build_sample(1, running + shortfall, running))
        .collect();
    prop_assert!(!SummedSample::sum_threads(&samples)?.multiplexed);
}

/// A reading from a GB10's Cortex-A725 cores under a Postgres-heavy test file.
#[test]
fn leaves_running_slightly_behind_enabled_unflagged() {
    let skewed = RawSample {
        value: 587_904_079,
        time_enabled: Duration::from_nanos(133_321_616),
        time_running: Duration::from_nanos(133_317_936),
    };
    assert!(!skewed.is_multiplexed());
}

#[property_test]
fn leaves_clean_threads_unflagged(
    #[strategy = vec(clean_sample(), 1..16)] threads: Vec<RawSample>,
) {
    let summed = SummedSample::sum_threads(&threads)?;
    prop_assert!(!summed.multiplexed);
    prop_assert_eq!(summed.time_enabled, summed.time_running);
}

#[property_test]
fn merges_hybrid_pmus_cleanly_only_when_core_types_cover_enabled_time(
    #[strategy = 0u64..1 << 40] enabled: u64,
    #[strategy = 0u64..1 << 40] core_share: u64,
    #[strategy = 0u64..1 << 20] shortfall: u64,
) {
    let on_core = core_share.min(enabled);
    let off_core = enabled - on_core;
    let shortfall = shortfall.min(off_core);
    let performance = build_sample(1, enabled, on_core);
    let efficiency = build_sample(1, enabled, off_core - shortfall);

    let merged = performance.merge_pmu_sample(&efficiency)?;
    prop_assert_eq!(
        merged.is_multiplexed(),
        Duration::from_nanos(shortfall) > CLOCK_SKEW_TOLERANCE
    );
}

#[property_test]
fn merges_by_adding_values_and_running_and_sharing_enabled(
    #[strategy = any_sample()] one: RawSample,
    #[strategy = any_sample()] other: RawSample,
) {
    let merged = one.merge_pmu_sample(&other)?;
    prop_assert_eq!(merged.value, one.value + other.value);
    prop_assert_eq!(merged.time_running, one.time_running + other.time_running);
    prop_assert_eq!(
        merged.time_enabled,
        one.time_enabled.max(other.time_enabled)
    );
}

#[property_test]
fn merges_before_or_after_subtracting_alike(
    #[strategy = (any_sample(), 0u64..1 << 40)] first: (RawSample, u64),
    #[strategy = (any_sample(), 0u64..1 << 40)] second: (RawSample, u64),
    #[strategy = 0u64..1 << 40] shared_enabled: u64,
    #[strategy = 0u64..1 << 40] enabled_growth: u64,
) {
    let with_enabled = |sample: RawSample, enabled: u64| RawSample {
        time_enabled: Duration::from_nanos(enabled),
        ..sample
    };
    let grow = |sample: RawSample, extra: u64| RawSample {
        value: sample.value + extra,
        time_enabled: sample.time_enabled + Duration::from_nanos(enabled_growth),
        time_running: sample.time_running + Duration::from_nanos(extra),
    };
    let before = [
        with_enabled(first.0, shared_enabled),
        with_enabled(second.0, shared_enabled),
    ];
    let after = [grow(before[0], first.1), grow(before[1], second.1)];

    let merged_first = after[0]
        .merge_pmu_sample(&after[1])?
        .subtract(&before[0].merge_pmu_sample(&before[1])?)?;
    let subtracted_first = after[0]
        .subtract(&before[0])?
        .merge_pmu_sample(&after[1].subtract(&before[1])?)?;
    prop_assert_eq!(merged_first, subtracted_first);
}

#[property_test]
fn subtracts_additively(#[strategy = growing_snapshots()] snapshots: [Vec<RawSample>; 3]) {
    let [start, middle, end] = snapshots;
    let delta = |later: &[RawSample], earlier: &[RawSample]| {
        let mut deltas = Vec::new();
        RawSample::subtract_every_thread(later, earlier, &mut deltas).map(|()| deltas)
    };

    let whole = delta(&end, &start)?;
    let joined: Vec<_> = delta(&middle, &start)?
        .iter()
        .zip(&delta(&end, &middle)?)
        .map(|(a, b)| add_samples(a, b))
        .collect();
    prop_assert_eq!(whole, joined);
}

#[property_test]
fn rejects_a_baseline_from_the_future(
    #[strategy = growing_snapshots()] snapshots: [Vec<RawSample>; 3],
) {
    let [start, middle, _] = snapshots;
    let mut deltas = Vec::new();
    let result = RawSample::subtract_every_thread(&start, &middle, &mut deltas);

    if start == middle {
        prop_assert!(result.is_ok());
    } else {
        prop_assert!(matches!(result, Err(CounterError::SampleWentBackwards)));
    }
}

#[property_test]
fn rejects_readings_of_different_threads(
    #[strategy = vec(any_sample(), 1..8)] threads: Vec<RawSample>,
) {
    let mut deltas = Vec::new();
    prop_assert!(matches!(
        RawSample::subtract_every_thread(&threads, &threads[1..], &mut deltas),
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
