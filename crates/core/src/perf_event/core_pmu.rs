//! This module holds `CorePmuSet`, the CPU's core PMUs: one on most machines, two on Intel hybrid
//! CPUs, where a thread moves between performance and efficiency cores. `CorePmu` is one of them.

use std::{fs, path::Path};

use perf_event_open_sys::bindings::PERF_PMU_TYPE_SHIFT;

/// Where the kernel lists perf event sources.
pub const EVENT_SOURCE_DEVICES: &str = "/sys/bus/event_source/devices";

const HYBRID_PMU_NAMES: [&str; 2] = ["cpu_core", "cpu_atom"];

/// # Core PMU Set
///
/// Every core PMU a thread can run on, so a counter is opened on each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CorePmuSet {
    pmus: Vec<CorePmu>,
}

impl CorePmuSet {
    /// # Detect System PMUs
    ///
    /// The core PMUs of this machine.
    pub fn detect_system() -> Self {
        Self::detect_in(Path::new(EVENT_SOURCE_DEVICES))
    }

    /// # Detect PMUs In
    ///
    /// The core PMUs listed under a sysfs devices directory: hybrid when both `cpu_core` and
    /// `cpu_atom` exist, generic otherwise.
    pub fn detect_in(devices_dir: &Path) -> Self {
        let hybrid: Vec<CorePmu> = HYBRID_PMU_NAMES
            .iter()
            .filter_map(|name| Self::read_pmu_type(&devices_dir.join(name).join("type")))
            .map(|pmu_type| CorePmu::Hybrid { pmu_type })
            .collect();

        if hybrid.len() == HYBRID_PMU_NAMES.len() {
            Self { pmus: hybrid }
        } else {
            Self::create_generic()
        }
    }

    /// # Create Generic Set
    ///
    /// The set for a CPU with one PMU covering every core.
    pub fn create_generic() -> Self {
        Self {
            pmus: vec![CorePmu::Generic],
        }
    }

    /// # Is Hybrid
    ///
    /// Whether the CPU has more than one core PMU.
    pub fn is_hybrid(&self) -> bool {
        self.pmus.len() > 1
    }

    /// # List PMUs
    ///
    /// The PMUs in this set.
    pub fn list_pmus(&self) -> &[CorePmu] {
        &self.pmus
    }

    fn read_pmu_type(path: &Path) -> Option<u32> {
        fs::read_to_string(path).ok()?.trim().parse().ok()
    }
}

/// # Core PMU
///
/// A PMU that counts instructions on some of the CPU's cores.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CorePmu {
    /// The single PMU that covers every core.
    Generic,
    /// One core type's PMU on a hybrid CPU, by its perf type id.
    Hybrid {
        /// The PMU's `type` from sysfs.
        pmu_type: u32,
    },
}

impl CorePmu {
    /// # Build Config
    ///
    /// `event` addressed to this PMU: hybrid PMUs put their type in the upper 32 bits.
    pub fn build_config(&self, event: u64) -> u64 {
        match self {
            Self::Generic => event,
            Self::Hybrid { pmu_type } => (u64::from(*pmu_type) << PERF_PMU_TYPE_SHIFT) | event,
        }
    }
}
