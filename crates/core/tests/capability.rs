//! Classifying why counting is unavailable from errnos, paranoid levels, seccomp and probe counts.

use instruction_counter_core::{UnavailableReason, capability::ProbeContext};
use proptest::{option, prelude::*, property_test};

fn any_probe_context() -> impl Strategy<Value = ProbeContext> {
    (
        option::of(prop_oneof![0i32..200, any::<i32>()]),
        option::of(-5i32..6),
        option::of(0u8..4),
        option::of(any::<u64>()),
        option::of(any::<u64>()),
        option::of(any::<u64>()),
        any::<bool>(),
    )
        .prop_map(
            |(
                errno,
                paranoid,
                seccomp_mode,
                probe_count,
                probe_enabled,
                probe_running,
                foreign_target,
            )| {
                ProbeContext {
                    errno,
                    paranoid,
                    seccomp_mode,
                    probe_count,
                    probe_enabled,
                    probe_running,
                    foreign_target,
                }
            },
        )
}

fn permission_errno() -> impl Strategy<Value = i32> {
    prop_oneof![Just(libc::EACCES), Just(libc::EPERM)]
}

fn build_failed_open(errno: i32, paranoid: i32, seccomp_mode: u8) -> ProbeContext {
    ProbeContext {
        errno: Some(errno),
        paranoid: Some(paranoid),
        seccomp_mode: Some(seccomp_mode),
        ..ProbeContext::default()
    }
}

fn build_probe(count: u64, enabled: u64, running: u64) -> ProbeContext {
    ProbeContext {
        probe_count: Some(count),
        probe_enabled: Some(enabled),
        probe_running: Some(running),
        ..ProbeContext::default()
    }
}

#[property_test]
fn classifies_every_context_and_every_failed_open(
    #[strategy = any_probe_context()] context: ProbeContext,
) {
    let reason = context.classify();
    if context.errno.is_some() {
        prop_assert!(reason.is_some());
    }
}

#[property_test]
fn blames_paranoid_above_two(
    #[strategy = permission_errno()] errno: i32,
    #[strategy = 3i32..100] paranoid: i32,
    #[strategy = 0u8..3] seccomp_mode: u8,
) {
    let context = build_failed_open(errno, paranoid, seccomp_mode);
    prop_assert_eq!(context.classify(), Some(UnavailableReason::Paranoid));
}

#[property_test]
fn blames_seccomp_for_a_denial_at_low_paranoid(#[strategy = -1i32..=2] paranoid: i32) {
    for errno in [libc::EPERM, libc::ENOSYS] {
        let context = build_failed_open(errno, paranoid, 2);
        prop_assert_eq!(context.classify(), Some(UnavailableReason::Seccomp));
    }
}

#[property_test]
fn blames_permission_without_seccomp_at_low_paranoid(
    #[strategy = permission_errno()] errno: i32,
    #[strategy = -1i32..=2] paranoid: i32,
) {
    let context = build_failed_open(errno, paranoid, 0);
    prop_assert_eq!(context.classify(), Some(UnavailableReason::Permission));
}

#[property_test]
fn blames_a_missing_pmu_when_the_event_doesnt_exist(
    #[strategy = prop_oneof![Just(libc::ENOENT), Just(libc::ENODEV), Just(libc::EOPNOTSUPP)]] errno: i32,
    #[strategy = -1i32..5] paranoid: i32,
    #[strategy = 0u8..3] seccomp_mode: u8,
) {
    let context = build_failed_open(errno, paranoid, seccomp_mode);
    prop_assert_eq!(context.classify(), Some(UnavailableReason::NoPmu));
}

#[property_test]
fn blames_a_missing_pmu_when_the_probe_counts_nothing(#[strategy = 1u64..1000] time: u64) {
    prop_assert_eq!(
        build_probe(0, time, time).classify(),
        Some(UnavailableReason::NoPmu)
    );
    prop_assert_eq!(
        build_probe(time, 0, 0).classify(),
        Some(UnavailableReason::NoPmu)
    );
}

#[property_test]
fn accepts_a_probe_that_counted_cleanly(
    #[strategy = 1u64..] count: u64,
    #[strategy = 1u64..] time: u64,
) {
    prop_assert_eq!(build_probe(count, time, time).classify(), None);
}

#[property_test]
fn flags_a_multiplexed_probe(
    #[strategy = 1u64..] count: u64,
    #[strategy = 2u64..] enabled: u64,
    #[strategy = 1u64..] cut: u64,
) {
    let running = enabled - cut.min(enabled - 1);
    prop_assert_eq!(
        build_probe(count, enabled, running).classify(),
        Some(UnavailableReason::Multiplexed)
    );
}

#[test]
fn reports_a_missing_process() {
    assert_eq!(
        build_failed_open(libc::ESRCH, 2, 0).classify(),
        Some(UnavailableReason::NoSuchProcess)
    );
}
