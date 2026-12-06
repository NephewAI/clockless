//! The capability probe reports counting as available on a machine with a PMU.

use instruction_counter_core::CapabilityReport;

#[test]
#[ignore = "needs a PMU"]
fn reports_counting_available() {
    let report = CapabilityReport::probe();
    assert!(report.is_available(), "{report:?}");
}
