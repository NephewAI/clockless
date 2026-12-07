//! This module holds `JsCounterScope`, what JavaScript asks to count, and its translation into a
//! `CounterTarget`; `JsScopeKind` is the kind of target.

use instruction_counter_core::{CounterTarget, InheritMode, JsErrorCode, TaskId};
use napi_derive::napi;

use crate::binding_error::BindingError;

/// # JS Counter Scope
///
/// What JavaScript asked to count.
#[napi(object)]
pub struct JsCounterScope {
    /// Which kind of target.
    pub scope: JsScopeKind,
    /// The process to attach to, for `pid`. It's an `f64` so napi can't wrap or truncate it.
    pub pid: Option<f64>,
    /// Whether forked processes are counted too; defaults to true.
    pub children: Option<bool>,
}

impl JsCounterScope {
    /// # Parse Target
    ///
    /// The `CounterTarget` this scope asks for.
    pub fn parse_target(&self) -> napi::Result<CounterTarget, JsErrorCode> {
        let inherit = if self.children.unwrap_or(true) {
            InheritMode::ThreadsAndChildren
        } else {
            InheritMode::ThreadsOnly
        };

        match self.scope {
            JsScopeKind::Thread => Ok(CounterTarget::CurrentThread),
            JsScopeKind::Process => Ok(CounterTarget::Process {
                process: TaskId::read_current_process(),
                inherit,
            }),
            JsScopeKind::Pid => Ok(CounterTarget::Process {
                process: Self::parse_pid(self.pid)?,
                inherit,
            }),
        }
    }

    /// A pid that is a whole number from 1 to `i32::MAX`.
    fn parse_pid(pid: Option<f64>) -> Result<TaskId, BindingError> {
        match pid {
            Some(pid) if pid.fract() == 0.0 && (1.0..=f64::from(i32::MAX)).contains(&pid) => {
                Ok(TaskId(pid as i32))
            }
            _ => Err(BindingError::InvalidPid),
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
