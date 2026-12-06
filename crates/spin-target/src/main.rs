//! `spin-target`, a test fixture: the process the pid-attach tests count from outside. It opens a
//! counter on itself, waits for `SIGUSR1` so a test can attach first, runs a fixed workload, and
//! logs the instructions it counted for itself as JSON on stdout.

use std::{hint::black_box, io, process};

use clap::Parser;
use eyre::{Result, WrapErr};
use instruction_counter_core::{CounterTarget, InstructionCounter};
use nix::sys::signal::{SigSet, Signal};
use tracing::info;
use tracing_subscriber::EnvFilter;

/// The signal that tells spin to start.
const START_SIGNAL: Signal = Signal::SIGUSR1;

/// Waits for SIGUSR1, spins, and logs its own instruction count
#[derive(Debug, Parser)]
#[command(about, long_about = None)]
struct SpinArguments {
    /// Iterations of the fixed workload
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
        .measure(|| run_fixed_workload(arguments.iterations))
        .wrap_err("counting the fixed workload")?;

    info!(
        instructions = reading.instructions,
        iterations = arguments.iterations,
        "spin finished; instructions counted in-thread"
    );
    Ok(())
}

/// An integer loop that retires the same instructions for the same `iterations` every time.
#[inline(never)]
fn run_fixed_workload(iterations: u64) -> u64 {
    let mut accumulator = 0u64;
    for index in 0..iterations {
        accumulator = black_box(
            accumulator
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(index),
        );
    }
    accumulator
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
