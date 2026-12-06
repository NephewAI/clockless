//! Retired user-space instruction counting with `perf_event_open`.

pub mod calibration;
pub mod classify;
pub mod counter;
pub mod event;
pub mod pmu;
pub mod probe;
pub mod reading;
pub mod task_set;
