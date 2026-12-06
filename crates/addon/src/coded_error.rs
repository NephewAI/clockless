//! This module turns errors into the coded messages `index.js` parses:
//! `instruction-counter:<code>:<errno>:<detail>`.

use instruction_counter_core::{CounterError, describe_errno};
use napi::bindgen_prelude::*;

const ERROR_PREFIX: &str = "instruction-counter";

/// # Convert Counter Error
///
/// A `CounterError` coded by where it happened; the detail is the error and its OS cause.
pub fn convert_counter_error(error: CounterError) -> Error {
    let code = match error {
        CounterError::CounterOpenFailed { .. }
        | CounterError::ThreadListFailed { .. }
        | CounterError::NoSuchProcess(_)
        | CounterError::UnstableThreadSet { .. } => "open-failed",
        CounterError::NotStarted => "not-started",
        CounterError::WrongThread { .. } => "wrong-thread",
        CounterError::PrecisionLoss(_) => "precision",
        CounterError::CounterReadFailed(_)
        | CounterError::SampleOverflow
        | CounterError::SampleWentBackwards
        | CounterError::SampleShapeMismatch => "read-failed",
    };
    build_coded_error(code, error.read_errno(), &error.describe_chain())
}

/// # Build Coded Error
///
/// An error JavaScript will turn into one of its error classes by `code`.
pub fn build_coded_error(code: &str, errno: Option<i32>, detail: &str) -> Error {
    let errno = errno.map_or("", describe_errno);
    Error::from_reason(format!("{ERROR_PREFIX}:{code}:{errno}:{detail}"))
}
