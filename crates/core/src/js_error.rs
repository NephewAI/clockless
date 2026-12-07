//! This module holds `JsErrorCode`, the `code` a JavaScript error gets, and the conversion of
//! `CounterError` into a napi error. It's only built with the `napi` feature.

use crate::CounterError;

/// # JS Error Code
///
/// The `code` property of a JavaScript error: an errno name like `EPERM`, or one of ours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JsErrorCode(pub &'static str);

impl AsRef<str> for JsErrorCode {
    fn as_ref(&self) -> &str {
        self.0
    }
}

impl From<CounterError> for napi::Error<JsErrorCode> {
    fn from(error: CounterError) -> Self {
        napi::Error::new(JsErrorCode(error.describe_code()), error.describe_chain())
    }
}
