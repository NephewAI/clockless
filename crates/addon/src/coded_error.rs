//! This module turns errors into the coded messages `index.js` parses:
//! `instruction-counter:<code>:<errno>:<detail>`.

use instruction_counter_core::{CounterError, CounterTarget, ProbeContext, describe_errno};
use napi::bindgen_prelude::*;

const ERROR_PREFIX: &str = "instruction-counter";

/// # Build Coded Error
///
/// An error JavaScript will turn into one of its error classes by `code`.
pub fn build_coded_error(code: &str, errno: Option<i32>, detail: &str) -> Error {
    let errno = errno.map_or("", describe_errno);
    Error::from_reason(format!("{ERROR_PREFIX}:{code}:{errno}:{detail}"))
}

/// # Convert Open Error
///
/// A failure to open a counter for `target`, coded by why counting is unavailable.
pub fn convert_open_error(error: &CounterError, target: CounterTarget) -> Error {
    let reason = error.classify(target);
    let detail = match ProbeContext::read_system().paranoid {
        Some(level) => format!("{} (perf_event_paranoid={level})", error.describe_chain()),
        None => error.describe_chain(),
    };
    build_coded_error(reason.describe_code(), error.read_errno(), &detail)
}

/// # Convert Counter Error
///
/// A failure while using an open counter.
pub fn convert_counter_error(error: CounterError) -> Error {
    let code = match error {
        CounterError::NotStarted => "not-started",
        CounterError::WrongThread { .. } => "wrong-thread",
        CounterError::PrecisionLoss(_) => "precision",
        _ => "read-failed",
    };
    build_coded_error(code, error.read_errno(), &error.describe_chain())
}
