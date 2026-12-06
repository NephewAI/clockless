//! The same workload gives the same count, and counts grow exactly with its length.

use eyre::{Result, bail};
use instruction_counter_core::CounterResult;
use proptest::{prelude::*, property_test, test_runner::Config};

use super::{assert_clean, count_fixed_workload, open_thread_counter};

/// How far, in instructions, counts may stray from perfectly affine in the workload length.
const AFFINE_TOLERANCE: i128 = 64;

#[property_test(config = Config { cases: 32, ..Config::default() })]
#[ignore = "needs a PMU"]
fn counts_workloads_affinely(
    #[strategy = 0u64..200_000] first: u64,
    #[strategy = 0u64..200_000] second: u64,
) {
    let mut counter = open_thread_counter()?;
    count_fixed_workload(&mut counter, 1_000)?;

    let empty = count_fixed_workload(&mut counter, 0)?;
    let one = count_fixed_workload(&mut counter, first)?;
    let other = count_fixed_workload(&mut counter, second)?;
    let both = count_fixed_workload(&mut counter, first + second)?;
    for reading in [&empty, &one, &other, &both] {
        assert_clean(reading);
    }

    prop_assert!(one.instructions <= both.instructions);
    let residual = i128::from(both.instructions) + i128::from(empty.instructions)
        - i128::from(one.instructions)
        - i128::from(other.instructions);
    prop_assert!(residual.abs() <= AFFINE_TOLERANCE, "residual {residual}");
}

#[test]
#[ignore = "needs a PMU"]
fn repeats_the_same_workload_exactly() -> Result<()> {
    let mut counter = open_thread_counter()?;
    count_fixed_workload(&mut counter, 1_000)?;

    let counts = (0..20)
        .map(|_| Ok(count_fixed_workload(&mut counter, 1_000_000)?.instructions))
        .collect::<CounterResult<Vec<u64>>>()?;
    let (Some(max), Some(min)) = (counts.iter().max(), counts.iter().min()) else {
        bail!("no counts were taken");
    };

    assert!(max - min <= 64, "spread {} over {counts:?}", max - min);
    Ok(())
}
