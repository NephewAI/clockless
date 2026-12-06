//! This module holds the calibration spin: a workload whose instruction count depends only on
//! its length, for probing counters and testing them.

use std::hint::black_box;

/// # Run Calibration Spin
///
/// An integer loop that retires the same instructions for the same `iterations` on any machine.
#[inline(never)]
pub fn run_calibration_spin(iterations: u64) -> u64 {
    let mut accumulator = 0u64;
    for index in 0..iterations {
        accumulator = black_box(
            accumulator
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(index),
        );
    }
    accumulator
}
