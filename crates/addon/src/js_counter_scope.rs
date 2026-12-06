//! This module holds `JsCounterScope`, what JavaScript asks to count, and its translation into a
//! `CounterTarget`.

use instruction_counter_core::{CounterTarget, InheritMode, TaskId};
use napi::bindgen_prelude::*;
use napi_derive::napi;

use crate::coded_error::build_coded_error;

/// # JS Counter Scope
///
/// What JavaScript asked to count.
#[napi(object)]
pub struct JsCounterScope {
    /// `thread`, `process` or `pid`.
    pub scope: String,
    /// The process to attach to, for `pid`.
    pub pid: Option<i32>,
    /// Whether forked processes are counted too; defaults to true.
    pub children: Option<bool>,
}

impl JsCounterScope {
    /// # Parse Target
    ///
    /// The `CounterTarget` this scope asks for.
    pub fn parse_target(&self) -> Result<CounterTarget> {
        let inherit = if self.children.unwrap_or(true) {
            InheritMode::ThreadsAndChildren
        } else {
            InheritMode::ThreadsOnly
        };

        match (self.scope.as_str(), self.pid) {
            ("thread", _) => Ok(CounterTarget::CurrentThread),
            ("process", _) => Ok(CounterTarget::Process {
                process: TaskId::read_current_process(),
                inherit,
            }),
            ("pid", Some(pid)) if pid > 0 => Ok(CounterTarget::Process {
                process: TaskId(pid),
                inherit,
            }),
            ("pid", _) => Err(build_coded_error(
                "invalid-scope",
                None,
                "pid must be a positive integer",
            )),
            (other, _) => Err(build_coded_error(
                "invalid-scope",
                None,
                &format!("unknown scope {other:?}"),
            )),
        }
    }
}
