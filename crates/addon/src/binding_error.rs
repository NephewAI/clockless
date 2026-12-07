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
    /// The counter was used after `closeCounter`.
    #[error("the counter is closed")]
    #[strum(serialize = "closed")]
    CounterClosed,

    /// A `pid` scope came without a whole pid from 1 to `i32::MAX`.
    #[error("pid must be an integer from 1 to 2147483647")]
    #[strum(serialize = "invalid-scope")]
    InvalidPid,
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
