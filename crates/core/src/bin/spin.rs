//! Attach target for tests: waits for a line on stdin, spins, and logs its own in-thread count.

use std::io::{self, BufRead};

use clap::Parser;
use instruction_counter_core::calibration::run_calibration_spin;
use instruction_counter_core::counter::{CounterTarget, InstructionCounter};
use tracing::info;
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(about = "Waits for a line on stdin, spins, and logs its own instruction count")]
struct SpinArguments {
    /// Iterations of the calibration spin.
    #[arg(default_value_t = 50_000_000)]
    iterations: u64,
}

fn main() {
    install_json_logging();
    let SpinArguments { iterations } = SpinArguments::parse();
    let mut counter = InstructionCounter::new(CounterTarget::CurrentThread)
        .expect("counting this thread's instructions is unavailable");
    info!(pid = std::process::id(), "ready");
    wait_for_start_signal();

    counter.start().expect("starting the counter failed");
    run_calibration_spin(iterations);
    let reading = counter.stop().expect("stopping the counter failed");
    info!(instructions = reading.instructions, iterations, "counted");
}

/// One JSON object per line on stdout; `RUST_LOG` sets the filter.
fn install_json_logging() {
    tracing_subscriber::fmt()
        .json()
        .flatten_event(true)
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_writer(io::stdout)
        .init();
}

fn wait_for_start_signal() {
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line).unwrap();
}
