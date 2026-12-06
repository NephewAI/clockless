//! Attach target for the tests. It opens a counter on itself, waits for `SIGUSR1` so a test can
//! attach to it first, runs the calibration spin, and logs the instructions it counted for itself
//! as JSON on stdout.

use std::{io, process};

use clap::Parser;
use instruction_counter_core::{
    CounterError, CounterTarget, InstructionCounter, calibration::run_calibration_spin,
};
use nix::sys::signal::{SigSet, Signal};
use thiserror::Error;
use tracing::{error, info};
use tracing_subscriber::EnvFilter;

/// The signal that tells spin to start.
const START_SIGNAL: Signal = Signal::SIGUSR1;

/// Waits for SIGUSR1, spins, and logs its own instruction count
#[derive(Debug, Parser)]
#[command(about, long_about = None)]
struct SpinArguments {
    /// Iterations of the calibration spin
    #[arg(default_value_t = 50_000_000)]
    iterations: u64,
}

/// # Spin Error
///
/// Why spin failed.
#[derive(Debug, Error)]
enum SpinError {
    #[error("counting failed: {0}")]
    Counter(#[from] CounterError),
    #[error("waiting for {START_SIGNAL} failed: {0}")]
    Signal(#[from] nix::Error),
}

fn main() {
    install_json_logging();

    if let Err(err) = run(SpinArguments::parse()) {
        error!(%err, "spin failed");
        process::exit(1);
    }
}

fn run(arguments: SpinArguments) -> Result<(), SpinError> {
    // Blocked before announcing the pid, so an early signal waits instead of killing us.
    let start_signal = SigSet::from(START_SIGNAL);
    start_signal.thread_block()?;

    let mut counter = InstructionCounter::new(CounterTarget::CurrentThread)?;
    info!(
        pid = process::id(),
        signal = %START_SIGNAL,
        "counter open; waiting for the start signal before spinning"
    );
    start_signal.wait()?;

    counter.start()?;
    run_calibration_spin(arguments.iterations);
    let reading = counter.stop()?;

    info!(
        instructions = reading.instructions,
        iterations = arguments.iterations,
        "spin finished; instructions counted in-thread"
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
