//! Tests that run anywhere: the logic is checked against simulated processes and samples, and
//! nothing opens a real counter.

mod counter_state_model;
mod perf_event_setup;
mod sample_arithmetic;
mod thread_set_opening;
mod unavailable_classification;
