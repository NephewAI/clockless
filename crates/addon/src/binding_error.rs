//! This module holds `BindingError`, the failures the bindings themselves can hit, and their
//! conversion into a napi error for JavaScript.

use instruction_counter_core::JsErrorCode;
use thiserror::Error;

/// # Binding Error
///
/// A failure in the bindings rather than in counting itself.
#[derive(Debug, Error)]
pub enum BindingError {
    /// The counter was used after `closeCounter`.
    #[error("the counter is closed")]
    CounterClosed,

    /// A `pid` scope came without a positive pid.
    #[error("pid must be a positive integer")]
    InvalidPid,
}

impl BindingError {
    /// # Describe Code
    ///
    /// The `code` JavaScript sees for this error.
    pub fn describe_code(&self) -> &'static str {
        match self {
            Self::CounterClosed => "closed",
            Self::InvalidPid => "invalid-scope",
        }
    }
}

impl From<BindingError> for napi::Error<JsErrorCode> {
    fn from(error: BindingError) -> Self {
        napi::Error::new(JsErrorCode(error.describe_code()), error.to_string())
    }
}
