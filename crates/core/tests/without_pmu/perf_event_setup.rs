//! Finding core PMUs in a fake sysfs, and the attributes a counter is opened with.

use std::{fs, path::PathBuf};

use eyre::Result;
use instruction_counter_core::{CorePmu, CorePmuSet, CounterRequest, InheritMode, TaskId};
use perf_event_open_sys::bindings::perf_event_attr;

/// A fake `event_source/devices` dir of `(name, type, cpus)`; core PMUs of hybrid CPUs list their `cpus`.
fn create_devices_dir(label: &str, pmus: &[(&str, &str, Option<&str>)]) -> Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!(
        "instruction-counter-{label}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    for (name, pmu_type, cpus) in pmus {
        fs::create_dir_all(dir.join(name))?;
        fs::write(dir.join(name).join("type"), pmu_type)?;
        if let Some(cpus) = cpus {
            fs::write(dir.join(name).join("cpus"), cpus)?;
        }
    }
    Ok(dir)
}

fn build_attributes(pmu: CorePmu, inherit: InheritMode) -> perf_event_attr {
    CounterRequest {
        task: TaskId(0),
        pmu,
        inherit,
    }
    .build_attributes()
}

#[test]
fn detects_a_generic_pmu() -> Result<()> {
    let dir = create_devices_dir(
        "generic",
        &[("cpu", "4\n", None), ("power_core", "15\n", None)],
    )?;
    assert_eq!(CorePmuSet::detect_in(&dir), CorePmuSet::create_generic());
    Ok(())
}

#[test]
fn detects_both_core_types_of_a_hybrid_cpu() -> Result<()> {
    let dir = create_devices_dir(
        "hybrid",
        &[
            ("cpu_core", "4\n", Some("0-7\n")),
            ("cpu_atom", "10\n", Some("8-15\n")),
        ],
    )?;
    let pmus = CorePmuSet::detect_in(&dir);

    assert!(pmus.is_hybrid());
    assert_eq!(
        pmus.list_pmus(),
        &[
            CorePmu::Hybrid { pmu_type: 10 },
            CorePmu::Hybrid { pmu_type: 4 }
        ]
    );
    Ok(())
}

#[test]
fn falls_back_to_generic_with_one_core_type() -> Result<()> {
    let dir = create_devices_dir("half", &[("cpu_core", "4\n", Some("0-7\n"))])?;
    assert!(!CorePmuSet::detect_in(&dir).is_hybrid());
    Ok(())
}

/// Arrow Lake H adds `cpu_lowpower` for its low-power E-cores.
#[test]
fn detects_every_core_type_of_a_three_tier_hybrid_cpu() -> Result<()> {
    let dir = create_devices_dir(
        "three-tier",
        &[
            ("cpu_core", "4\n", Some("0-5\n")),
            ("cpu_atom", "10\n", Some("6-13\n")),
            ("cpu_lowpower", "11\n", Some("14-15\n")),
        ],
    )?;
    assert_eq!(CorePmuSet::detect_in(&dir).list_pmus().len(), 3);
    Ok(())
}

/// ARM big.LITTLE CPUs name their core PMUs after the core design.
#[test]
fn detects_both_core_types_of_an_arm_big_little_cpu() -> Result<()> {
    let dir = create_devices_dir(
        "big-little",
        &[
            ("armv8_cortex_a55", "8\n", Some("0-3\n")),
            ("armv8_cortex_a78", "9\n", Some("4-7\n")),
        ],
    )?;
    assert_eq!(
        CorePmuSet::detect_in(&dir).list_pmus(),
        &[
            CorePmu::Hybrid { pmu_type: 8 },
            CorePmu::Hybrid { pmu_type: 9 }
        ]
    );
    Ok(())
}

#[test]
fn excludes_kernel_hypervisor_and_guest_in_every_mode() {
    for inherit in [
        InheritMode::Disabled,
        InheritMode::ThreadsOnly,
        InheritMode::ThreadsAndChildren,
    ] {
        let attributes = build_attributes(CorePmu::Generic, inherit);
        assert_eq!(attributes.exclude_kernel(), 1);
        assert_eq!(attributes.exclude_hv(), 1);
        assert_eq!(attributes.exclude_guest(), 1);
        assert_eq!(attributes.exclude_user(), 0);
    }
}

#[test]
fn sets_the_inherit_flags_for_each_mode() {
    let inherit_flags = |mode| {
        let attributes = build_attributes(CorePmu::Generic, mode);
        (attributes.inherit(), attributes.inherit_thread())
    };

    assert_eq!(inherit_flags(InheritMode::Disabled), (0, 0));
    assert_eq!(inherit_flags(InheritMode::ThreadsOnly), (1, 1));
    assert_eq!(inherit_flags(InheritMode::ThreadsAndChildren), (1, 0));
}

#[test]
fn puts_the_hybrid_pmu_type_in_the_config() {
    let config = |pmu| build_attributes(pmu, InheritMode::Disabled).config;

    assert_eq!(config(CorePmu::Generic), 1);
    assert_eq!(config(CorePmu::Hybrid { pmu_type: 10 }), (10 << 32) | 1);
}
