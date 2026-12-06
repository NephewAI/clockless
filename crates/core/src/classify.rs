use std::fs;

/// Why counting is unavailable, or why a counter could not be opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnavailableReason {
    NoPmu,
    Paranoid,
    Seccomp,
    Multiplexed,
    Permission,
    NoSuchProcess,
    ResourceLimit,
    UnknownFailure,
}

impl UnavailableReason {
    /// The reason code exposed to JS.
    pub fn describe_code(self) -> &'static str {
        match self {
            Self::NoPmu => "no-pmu",
            Self::Paranoid => "paranoid",
            Self::Seccomp => "seccomp",
            Self::Multiplexed => "multiplexed",
            Self::Permission => "permission",
            Self::NoSuchProcess => "no-such-process",
            Self::ResourceLimit => "resource-limit",
            Self::UnknownFailure => "unknown",
        }
    }
}

/// Everything the classifier looks at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProbeContext {
    /// errno from `perf_event_open`, or `None` when it succeeded.
    pub errno: Option<i32>,
    /// `kernel.perf_event_paranoid`, when readable.
    pub paranoid: Option<i32>,
    /// `Seccomp:` from `/proc/self/status` (0 none, 1 strict, 2 filter).
    pub seccomp_mode: Option<u8>,
    /// Instructions the probe counted, when it opened.
    pub probe_count: Option<u64>,
    pub probe_enabled: Option<u64>,
    pub probe_running: Option<u64>,
    /// True when the target is another process rather than this thread.
    pub foreign_target: bool,
}

/// Paranoid levels above this block unprivileged counting of one's own threads.
const MAX_UNPRIVILEGED_PARANOID: i32 = 2;

/// Classifies a probe or open outcome; `None` means counting works.
pub fn classify_probe_outcome(context: &ProbeContext) -> Option<UnavailableReason> {
    match context.errno {
        Some(errno) => Some(classify_open_errno(errno, context)),
        None => classify_probe_reading(context),
    }
}

fn classify_open_errno(errno: i32, context: &ProbeContext) -> UnavailableReason {
    let paranoid_blocks = context
        .paranoid
        .is_some_and(|level| level > MAX_UNPRIVILEGED_PARANOID);
    let filtered = context.seccomp_mode == Some(2);
    match errno {
        libc::ENOENT | libc::ENODEV | libc::EOPNOTSUPP | libc::EINVAL => UnavailableReason::NoPmu,
        libc::ESRCH => UnavailableReason::NoSuchProcess,
        libc::EMFILE | libc::ENFILE | libc::ENOMEM | libc::ENOSPC => {
            UnavailableReason::ResourceLimit
        }
        libc::ENOSYS if filtered => UnavailableReason::Seccomp,
        libc::ENOSYS => UnavailableReason::NoPmu,
        libc::EACCES | libc::EPERM if paranoid_blocks => UnavailableReason::Paranoid,
        libc::EACCES | libc::EPERM if filtered => UnavailableReason::Seccomp,
        libc::EACCES | libc::EPERM => UnavailableReason::Permission,
        _ => UnavailableReason::UnknownFailure,
    }
}

fn classify_probe_reading(context: &ProbeContext) -> Option<UnavailableReason> {
    if context.foreign_target {
        return None;
    }
    let count = context.probe_count.unwrap_or(0);
    let running = context.probe_running.unwrap_or(0);
    if count == 0 || running == 0 {
        return Some(UnavailableReason::NoPmu);
    }
    if Some(running) != context.probe_enabled {
        return Some(UnavailableReason::Multiplexed);
    }
    None
}

pub fn read_paranoid_level() -> Option<i32> {
    fs::read_to_string("/proc/sys/kernel/perf_event_paranoid")
        .ok()?
        .trim()
        .parse()
        .ok()
}

pub fn read_seccomp_mode() -> Option<u8> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    parse_seccomp_mode(&status)
}

fn parse_seccomp_mode(status: &str) -> Option<u8> {
    status
        .lines()
        .find_map(|line| line.strip_prefix("Seccomp:"))?
        .trim()
        .parse()
        .ok()
}

/// Symbolic errno name for error messages.
pub fn describe_errno(errno: i32) -> &'static str {
    match errno {
        libc::EPERM => "EPERM",
        libc::ENOENT => "ENOENT",
        libc::ESRCH => "ESRCH",
        libc::EACCES => "EACCES",
        libc::ENODEV => "ENODEV",
        libc::EINVAL => "EINVAL",
        libc::EMFILE => "EMFILE",
        libc::ENFILE => "ENFILE",
        libc::ENOMEM => "ENOMEM",
        libc::ENOSPC => "ENOSPC",
        libc::ENOSYS => "ENOSYS",
        libc::EOPNOTSUPP => "EOPNOTSUPP",
        libc::EBUSY => "EBUSY",
        _ => "EUNKNOWN",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn any_context() -> impl Strategy<Value = ProbeContext> {
        (
            prop::option::of(prop_oneof![0i32..200, any::<i32>()]),
            prop::option::of(-5i32..6),
            prop::option::of(0u8..4),
            prop::option::of(any::<u64>()),
            prop::option::of(any::<u64>()),
            prop::option::of(any::<u64>()),
            any::<bool>(),
        )
            .prop_map(
                |(errno, paranoid, seccomp_mode, count, enabled, running, foreign)| ProbeContext {
                    errno,
                    paranoid,
                    seccomp_mode,
                    probe_count: count,
                    probe_enabled: enabled,
                    probe_running: running,
                    foreign_target: foreign,
                },
            )
    }

    fn build_failure(errno: i32, paranoid: i32, seccomp_mode: u8) -> ProbeContext {
        ProbeContext {
            errno: Some(errno),
            paranoid: Some(paranoid),
            seccomp_mode: Some(seccomp_mode),
            ..ProbeContext::default()
        }
    }

    proptest! {
        #[test]
        fn classifies_any_context_without_panicking(context in any_context()) {
            let reason = classify_probe_outcome(&context);
            if context.errno.is_some() {
                prop_assert!(reason.is_some());
            }
        }

        #[test]
        fn blames_paranoid_above_two(errno in prop_oneof![Just(libc::EACCES), Just(libc::EPERM)], paranoid in 3i32..100, seccomp in 0u8..3) {
            prop_assert_eq!(classify_probe_outcome(&build_failure(errno, paranoid, seccomp)), Some(UnavailableReason::Paranoid));
        }

        #[test]
        fn blames_seccomp_for_eperm_at_low_paranoid(paranoid in -1i32..=2) {
            prop_assert_eq!(classify_probe_outcome(&build_failure(libc::EPERM, paranoid, 2)), Some(UnavailableReason::Seccomp));
            prop_assert_eq!(classify_probe_outcome(&build_failure(libc::ENOSYS, paranoid, 2)), Some(UnavailableReason::Seccomp));
        }

        #[test]
        fn blames_permission_without_seccomp_at_low_paranoid(errno in prop_oneof![Just(libc::EACCES), Just(libc::EPERM)], paranoid in -1i32..=2) {
            prop_assert_eq!(classify_probe_outcome(&build_failure(errno, paranoid, 0)), Some(UnavailableReason::Permission));
        }

        #[test]
        fn blames_missing_pmu_for_absent_events(errno in prop_oneof![Just(libc::ENOENT), Just(libc::ENODEV), Just(libc::EOPNOTSUPP)], paranoid in -1i32..5, seccomp in 0u8..3) {
            prop_assert_eq!(classify_probe_outcome(&build_failure(errno, paranoid, seccomp)), Some(UnavailableReason::NoPmu));
        }

        #[test]
        fn blames_missing_pmu_for_dead_counters(count in prop_oneof![Just(0u64), 1u64..1000], running in prop_oneof![Just(0u64), 1u64..1000]) {
            prop_assume!(count == 0 || running == 0);
            let context = ProbeContext { probe_count: Some(count), probe_enabled: Some(running), probe_running: Some(running), ..ProbeContext::default() };
            prop_assert_eq!(classify_probe_outcome(&context), Some(UnavailableReason::NoPmu));
        }

        #[test]
        fn accepts_clean_live_counters(count in 1u64.., time in 1u64..) {
            let context = ProbeContext { probe_count: Some(count), probe_enabled: Some(time), probe_running: Some(time), ..ProbeContext::default() };
            prop_assert_eq!(classify_probe_outcome(&context), None);
        }

        #[test]
        fn flags_multiplexed_probes(count in 1u64.., enabled in 2u64.., cut in 1u64..) {
            let running = enabled - cut.min(enabled - 1);
            let context = ProbeContext { probe_count: Some(count), probe_enabled: Some(enabled), probe_running: Some(running), ..ProbeContext::default() };
            prop_assert_eq!(classify_probe_outcome(&context), Some(UnavailableReason::Multiplexed));
        }
    }

    #[test]
    fn parses_the_seccomp_line() {
        let status = "Name:\tnode\nSeccomp:\t2\nSeccomp_filters:\t1\n";
        assert_eq!(parse_seccomp_mode(status), Some(2));
        assert_eq!(parse_seccomp_mode("Name:\tnode\n"), None);
    }

    #[test]
    fn maps_esrch_to_a_missing_process() {
        assert_eq!(
            classify_probe_outcome(&build_failure(libc::ESRCH, 2, 0)),
            Some(UnavailableReason::NoSuchProcess)
        );
    }
}
