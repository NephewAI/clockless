use std::fs;
use std::path::Path;

/// Default sysfs directory listing perf event sources.
pub const EVENT_SOURCE_DEVICES: &str = "/sys/bus/event_source/devices";

const HYBRID_PMU_NAMES: [&str; 2] = ["cpu_core", "cpu_atom"];

/// Which core PMU an instruction event is opened on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CorePmu {
    Generic,
    Hybrid { pmu_type: u32 },
}

/// Core PMUs to open per thread: one normally, two on hybrid CPUs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CorePmuSet {
    pmus: Vec<CorePmu>,
}

impl CorePmuSet {
    pub fn create_generic() -> Self {
        Self {
            pmus: vec![CorePmu::Generic],
        }
    }

    pub fn list_pmus(&self) -> &[CorePmu] {
        &self.pmus
    }

    pub fn is_hybrid(&self) -> bool {
        self.pmus.len() > 1
    }
}

/// Detects hybrid core PMUs (`cpu_core` and `cpu_atom`) under a sysfs devices directory.
pub fn detect_core_pmus(devices_dir: &Path) -> CorePmuSet {
    let hybrid: Vec<CorePmu> = HYBRID_PMU_NAMES
        .iter()
        .filter_map(|name| read_pmu_type(&devices_dir.join(name).join("type")))
        .map(|pmu_type| CorePmu::Hybrid { pmu_type })
        .collect();
    if hybrid.len() == HYBRID_PMU_NAMES.len() {
        CorePmuSet { pmus: hybrid }
    } else {
        CorePmuSet::create_generic()
    }
}

fn read_pmu_type(path: &Path) -> Option<u32> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_pmu(root: &Path, name: &str, pmu_type: &str) {
        fs::create_dir_all(root.join(name)).unwrap();
        fs::write(root.join(name).join("type"), pmu_type).unwrap();
    }

    fn create_temp_dir(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ic-pmu-{label}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_generic_when_only_cpu_exists() {
        let dir = create_temp_dir("generic");
        write_pmu(&dir, "cpu", "4\n");
        assert_eq!(detect_core_pmus(&dir), CorePmuSet::create_generic());
    }

    #[test]
    fn detects_hybrid_when_core_and_atom_exist() {
        let dir = create_temp_dir("hybrid");
        write_pmu(&dir, "cpu_core", "4\n");
        write_pmu(&dir, "cpu_atom", "10\n");
        let set = detect_core_pmus(&dir);
        assert!(set.is_hybrid());
        assert_eq!(
            set.list_pmus(),
            &[
                CorePmu::Hybrid { pmu_type: 4 },
                CorePmu::Hybrid { pmu_type: 10 }
            ]
        );
    }

    #[test]
    fn falls_back_to_generic_when_one_hybrid_pmu_is_missing() {
        let dir = create_temp_dir("half");
        write_pmu(&dir, "cpu_core", "4\n");
        assert!(!detect_core_pmus(&dir).is_hybrid());
    }
}
