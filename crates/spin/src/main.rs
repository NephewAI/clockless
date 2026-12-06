//! Attach target for tests: waits for a line on stdin, spins, prints its own in-thread count.

use std::io::{self, BufRead, Write};

use instruction_counter_core::calibration::run_calibration_spin;
use instruction_counter_core::counter::CounterTarget;
use instruction_counter_core::event::TaskId;
use instruction_counter_core::probe::open_instruction_counter;

fn main() {
    let iterations: u64 = std::env::args()
        .nth(1)
        .and_then(|arg| arg.parse().ok())
        .unwrap_or(50_000_000);
    let mut counter = open_instruction_counter(CounterTarget::CurrentThread).ok();
    println!("ready {}", std::process::id());
    io::stdout().flush().unwrap();
    wait_for_start_signal();

    let thread = TaskId::read_current_thread();
    if let Some(counter) = counter.as_mut() {
        counter.start_counting(thread).unwrap();
    }
    run_calibration_spin(iterations);
    let own = counter
        .as_mut()
        .map(|counter| counter.stop_counting(thread).unwrap().instructions);
    println!("own {}", own.map_or("none".to_string(), |c| c.to_string()));
}

fn wait_for_start_signal() {
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line).unwrap();
}
