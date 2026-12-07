//! Tests that run anywhere: the logic is checked against simulated processes and samples, and
//! nothing opens a real counter.

mod instruction_counter_model;
mod perf_event_setup;
mod process_threads;
mod sample_arithmetic;
mod user_counter_page;
