//! Attach target for the tests: waits for a line on stdin, runs the calibration spin, and logs the
//! instructions it counted for itself as JSON on stdout.

use std::{
    io::{self, BufRead},
    process,
};

use clap::Parser;
use instruction_counter_core::{
    CounterResult, CounterTarget, InstructionCounter, calibration::run_calibration_spin,
};
use tracing::{error, info};
use tracing_subscriber::EnvFilter;

/// Waits for a line on stdin, spins, and logs its own instruction count
#[derive(Debug, Parser)]
#[command(about, long_about = None)]
struct SpinArguments {
    /// Iterations of the calibration spin
    #[arg(default_value_t = 50_000_000)]
    iterations: u64,
}

fn main() {
    install_json_logging();

    if let Err(err) = run(SpinArguments::parse()) {
        error!(%err, "spin failed");
        process::exit(1);
    }
}

fn run(arguments: SpinArguments) -> CounterResult<()> {
    let mut counter = InstructionCounter::new(CounterTarget::CurrentThread)?;
    info!(pid = process::id(), "ready");
    wait_for_start_signal();

    counter.start()?;
    run_calibration_spin(arguments.iterations);
    let reading = counter.stop()?;

    info!(
        instructions = reading.instructions,
        iterations = arguments.iterations,
        "counted"
    );
    Ok(())
}

/// One JSON object per line on stdout; `RUST_LOG` sets the filter.
fn install_json_logging() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .json()
        .flatten_event(true)
        .with_env_filter(filter)
        .with_writer(io::stdout)
        .init();
}

fn wait_for_start_signal() {
    let mut line = String::new();
    let _ = io::stdin().lock().read_line(&mut line);
}
