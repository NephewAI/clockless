//! This module holds `BindingError`, the failures the bindings themselves can hit, and their
//! conversion into a napi error for JavaScript.

use instruction_counter_core::JsErrorCode;
use strum::IntoStaticStr;
use thiserror::Error;

/// # Binding Error
///
/// A failure in the bindings rather than in counting itself. Each variant's `strum` name is the
/// `code` JavaScript sees.
#[derive(Debug, Error, IntoStaticStr)]
pub enum BindingError {
    /// The counter was used after `close`.
    #[error("the counter is closed")]
    #[strum(serialize = "closed")]
    CounterClosed,

    /// A `pid` scope came without a whole pid from 1 to `i32::MAX`.
    #[error("pid must be an integer from 1 to 2147483647")]
    #[strum(serialize = "invalid-scope")]
    InvalidPid,

    /// A counter function was called with an operation number other than 0 to 3.
    #[error("unknown counter operation {0}; expected 0 (start), 1 (read), 2 (stop) or 3 (close)")]
    #[strum(serialize = "unknown-operation")]
    UnknownOperation(f64),

    /// A Node-API call failed while setting up the reading array or a counter function.
    #[error("a Node-API call failed with status {0}")]
    #[strum(serialize = "napi-failed")]
    NapiCallFailed(i32),
}

impl From<&BindingError> for JsErrorCode {
    fn from(error: &BindingError) -> Self {
        Self(<&str>::from(error).to_owned())
    }
}

impl From<BindingError> for napi::Error<JsErrorCode> {
    fn from(error: BindingError) -> Self {
        napi::Error::new(JsErrorCode::from(&error), error.to_string())
    }
}
