//! This module holds `JsErrorCode`, the `code` a JavaScript error gets, and the conversion of
//! `CounterError` into a napi error. It's only built with the `napi` feature.

use nix::errno::Errno;

use crate::CounterError;

/// # JS Error Code
///
/// The `code` property of a JavaScript error: an errno name like `EPERM`, or one of ours.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsErrorCode(pub String);

impl AsRef<str> for JsErrorCode {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl From<&CounterError> for JsErrorCode {
    /// The errno name when the OS reported one, like Node's own errors, else the variant's code.
    fn from(error: &CounterError) -> Self {
        match error.read_errno() {
            Some(errno) => Self(format!("{:?}", Errno::from_raw(errno))),
            None => Self(<&str>::from(error).to_owned()),
        }
    }
}

impl From<CounterError> for napi::Error<JsErrorCode> {
    fn from(error: CounterError) -> Self {
        napi::Error::new(JsErrorCode::from(&error), error.describe_chain())
    }
}
