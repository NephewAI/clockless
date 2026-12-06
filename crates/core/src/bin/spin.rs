//! Attach target for tests: waits for a line on stdin, spins, prints its own in-thread count.

use std::io::{self, BufRead, Write};

use clap::Parser;
use instruction_counter_core::calibration::run_calibration_spin;
use instruction_counter_core::counter::CounterTarget;
use instruction_counter_core::event::TaskId;
use instruction_counter_core::probe::open_instruction_counter;

#[derive(Parser)]
#[command(about = "Waits for a line on stdin, spins, and prints its own instruction count")]
struct SpinArguments {
    /// Iterations of the calibration spin.
    #[arg(default_value_t = 50_000_000)]
    iterations: u64,
}

fn main() {
    let SpinArguments { iterations } = SpinArguments::parse();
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
