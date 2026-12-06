//! Finding core PMUs in a fake sysfs, and the attributes a counter is opened with.

use std::{fs, path::PathBuf};

use eyre::Result;
use instruction_counter_core::{
    CorePmu, CorePmuSet, CounterRequest, InheritMode, PerfEventAttributes, TaskId, attribute_flags,
};

fn create_devices_dir(label: &str, pmus: &[(&str, &str)]) -> Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!(
        "instruction-counter-{label}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    for (name, pmu_type) in pmus {
        fs::create_dir_all(dir.join(name))?;
        fs::write(dir.join(name).join("type"), pmu_type)?;
    }
    Ok(dir)
}

fn build_flags(pmu: CorePmu, inherit: InheritMode) -> u64 {
    PerfEventAttributes::build(&CounterRequest {
        task: TaskId(0),
        pmu,
        inherit,
    })
    .flags
}

#[test]
fn detects_a_generic_pmu() -> Result<()> {
    let dir = create_devices_dir("generic", &[("cpu", "4\n")])?;
    assert_eq!(CorePmuSet::detect_in(&dir), CorePmuSet::create_generic());
    Ok(())
}

#[test]
fn detects_both_core_types_of_a_hybrid_cpu() -> Result<()> {
    let dir = create_devices_dir("hybrid", &[("cpu_core", "4\n"), ("cpu_atom", "10\n")])?;
    let pmus = CorePmuSet::detect_in(&dir);

    assert!(pmus.is_hybrid());
    assert_eq!(
        pmus.list_pmus(),
        &[
            CorePmu::Hybrid { pmu_type: 4 },
            CorePmu::Hybrid { pmu_type: 10 }
        ]
    );
    Ok(())
}

#[test]
fn falls_back_to_generic_with_one_core_type() -> Result<()> {
    let dir = create_devices_dir("half", &[("cpu_core", "4\n")])?;
    assert!(!CorePmuSet::detect_in(&dir).is_hybrid());
    Ok(())
}

#[test]
fn excludes_kernel_hypervisor_and_guest_in_every_mode() {
    let excluded = attribute_flags::EXCLUDE_KERNEL
        | attribute_flags::EXCLUDE_HV
        | attribute_flags::EXCLUDE_GUEST;
    for inherit in [
        InheritMode::Disabled,
        InheritMode::ThreadsOnly,
        InheritMode::ThreadsAndChildren,
    ] {
        assert_eq!(build_flags(CorePmu::Generic, inherit) & excluded, excluded);
    }
}

#[test]
fn sets_the_inherit_flags_for_each_mode() {
    let inherit_flags = |mode| {
        build_flags(CorePmu::Generic, mode)
            & (attribute_flags::INHERIT | attribute_flags::INHERIT_THREAD)
    };

    assert_eq!(inherit_flags(InheritMode::Disabled), 0);
    assert_eq!(
        inherit_flags(InheritMode::ThreadsOnly),
        attribute_flags::INHERIT | attribute_flags::INHERIT_THREAD
    );
    assert_eq!(
        inherit_flags(InheritMode::ThreadsAndChildren),
        attribute_flags::INHERIT
    );
}

#[test]
fn puts_the_hybrid_pmu_type_in_the_config() {
    let config = |pmu| {
        PerfEventAttributes::build(&CounterRequest {
            task: TaskId(0),
            pmu,
            inherit: InheritMode::Disabled,
        })
        .config
    };

    assert_eq!(config(CorePmu::Generic), 1);
    assert_eq!(config(CorePmu::Hybrid { pmu_type: 10 }), (10 << 32) | 1);
}
