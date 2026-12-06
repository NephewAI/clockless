//! Attach target for the tests. It opens a counter on itself, waits for `SIGUSR1` so a test can
//! attach to it first, runs the calibration spin, and logs the instructions it counted for itself
//! as JSON on stdout.

use std::{io, process};

use clap::Parser;
use eyre::{Result, WrapErr};
use instruction_counter_core::{
    CounterTarget, InstructionCounter, calibration::run_calibration_spin,
};
use nix::sys::signal::{SigSet, Signal};
use tracing::info;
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

fn main() -> Result<()> {
    color_eyre::install()?;
    install_json_logging();
    run(SpinArguments::parse())
}

fn run(arguments: SpinArguments) -> Result<()> {
    let start_signal = SigSet::from(START_SIGNAL);
    start_signal
        .thread_block()
        .wrap_err_with(|| format!("blocking {START_SIGNAL} before waiting for it"))?;

    let mut counter = InstructionCounter::new(CounterTarget::CurrentThread)
        .wrap_err("opening a counter on this thread")?;
    info!(
        pid = process::id(),
        signal = %START_SIGNAL,
        "counter open; waiting for the start signal before spinning"
    );
    start_signal
        .wait()
        .wrap_err_with(|| format!("waiting for {START_SIGNAL}"))?;

    let (_, reading) = counter
        .measure(|| run_calibration_spin(arguments.iterations))
        .wrap_err("counting the calibration spin")?;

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
