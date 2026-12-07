//! This module holds `JsCounterScope`, what JavaScript asks to count, and its translation into a
//! `CounterTarget`; `JsScopeKind` is the kind of target.

use instruction_counter_core::{CounterTarget, InheritMode, TaskId};
use napi::bindgen_prelude::*;
use napi_derive::napi;

/// # JS Counter Scope
///
/// What JavaScript asked to count.
#[napi(object)]
pub struct JsCounterScope {
    /// Which kind of target.
    pub scope: JsScopeKind,
    /// The process to attach to, for `pid`.
    pub pid: Option<i32>,
    /// Whether forked processes are counted too; defaults to true.
    pub children: Option<bool>,
}

impl JsCounterScope {
    /// # Parse Target
    ///
    /// The `CounterTarget` this scope asks for.
    pub fn parse_target(&self) -> napi::Result<CounterTarget, String> {
        let inherit = if self.children.unwrap_or(true) {
            InheritMode::ThreadsAndChildren
        } else {
            InheritMode::ThreadsOnly
        };

        match (&self.scope, self.pid) {
            (JsScopeKind::Thread, _) => Ok(CounterTarget::CurrentThread),
            (JsScopeKind::Process, _) => Ok(CounterTarget::Process {
                process: TaskId::read_current_process(),
                inherit,
            }),
            (JsScopeKind::Pid, Some(pid)) if pid > 0 => Ok(CounterTarget::Process {
                process: TaskId(pid),
                inherit,
            }),
            (JsScopeKind::Pid, _) => Err(Error::new(
                "invalid-scope".to_string(),
                "pid must be a positive integer",
            )),
        }
    }
}

/// # JS Scope Kind
///
/// Which kind of target JavaScript asked for: `"thread"`, `"process"` or `"pid"`.
#[napi(string_enum = "lowercase")]
pub enum JsScopeKind {
    /// The calling thread.
    Thread,
    /// Every thread of this process.
    Process,
    /// Every thread of the process in `pid`.
    Pid,
}
