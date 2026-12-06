//! N-API layer; `index.js` wraps it into the public API.

use instruction_counter_core::calibration;
use instruction_counter_core::classify::describe_errno;
use instruction_counter_core::counter::{
    CounterState, CounterStateError, CounterTarget, OpenedEventSet,
};
use instruction_counter_core::event::{InheritMode, TaskId};
use instruction_counter_core::probe::{
    CounterOpenFailure, open_instruction_counter, probe_capability,
};
use instruction_counter_core::reading::{SummedSample, convert_to_safe_number};
use napi::bindgen_prelude::*;
use napi_derive::napi;

/// Errors cross into JS as `instruction-counter:<code>:<errno>:<detail>`.
const ERROR_PREFIX: &str = "instruction-counter";

fn build_coded_error(code: &str, errno: Option<i32>, detail: &str) -> Error {
    let errno = errno.map_or("", describe_errno);
    Error::from_reason(format!("{ERROR_PREFIX}:{code}:{errno}:{detail}"))
}

#[napi(object)]
pub struct JsCounterScope {
    pub scope: String,
    pub pid: Option<i32>,
    pub children: Option<bool>,
}

#[napi(object)]
pub struct JsCounterReading {
    pub instructions: f64,
    pub time_enabled_ns: f64,
    pub time_running_ns: f64,
    pub multiplexed: bool,
}

#[napi(object)]
pub struct JsCapabilityReport {
    pub available: bool,
    pub reason: Option<String>,
    pub errno: Option<String>,
    pub paranoid: Option<i32>,
    pub seccomp_mode: Option<u32>,
    pub hybrid: bool,
}

#[napi]
pub struct NativeInstructionCounter {
    state: CounterState<OpenedEventSet>,
}

#[napi]
impl NativeInstructionCounter {
    #[napi]
    pub fn start_counting(&mut self) -> Result<()> {
        let caller = TaskId::read_current_thread();
        self.state
            .start_counting(caller)
            .map_err(convert_state_error)
    }

    #[napi]
    pub fn read_delta(&mut self) -> Result<JsCounterReading> {
        let caller = TaskId::read_current_thread();
        let reading = self.state.read_delta(caller).map_err(convert_state_error)?;
        convert_reading(&reading)
    }

    #[napi]
    pub fn stop_counting(&mut self) -> Result<JsCounterReading> {
        let caller = TaskId::read_current_thread();
        let reading = self
            .state
            .stop_counting(caller)
            .map_err(convert_state_error)?;
        convert_reading(&reading)
    }

    #[napi]
    pub fn close_counter(&mut self) {
        self.state.close_counter();
    }
}

#[napi]
pub fn open_native_counter(scope: JsCounterScope) -> Result<NativeInstructionCounter> {
    let target = parse_counter_target(&scope)?;
    let state = open_instruction_counter(target).map_err(convert_open_failure)?;
    Ok(NativeInstructionCounter { state })
}

fn parse_counter_target(scope: &JsCounterScope) -> Result<CounterTarget> {
    let inherit = if scope.children.unwrap_or(true) {
        InheritMode::ThreadsAndChildren
    } else {
        InheritMode::ThreadsOnly
    };
    match (scope.scope.as_str(), scope.pid) {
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

fn convert_open_failure(failure: CounterOpenFailure) -> Error {
    let detail = match (failure.unstable, failure.paranoid) {
        (true, _) => "threads kept appearing while the counter was opening".to_string(),
        (false, Some(level)) => format!("perf_event_paranoid={level}"),
        (false, None) => String::new(),
    };
    build_coded_error(failure.reason.describe_code(), failure.errno, &detail)
}

fn convert_state_error(error: CounterStateError) -> Error {
    match error {
        CounterStateError::NotStarted => {
            build_coded_error("not-started", None, "call start() first")
        }
        CounterStateError::AlreadyClosed => {
            build_coded_error("closed", None, "the counter is closed")
        }
        CounterStateError::WrongThread { owner, caller } => build_coded_error(
            "wrong-thread",
            None,
            &format!("opened on thread {}, used from {}", owner.0, caller.0),
        ),
        CounterStateError::ReadFailed { errno } => {
            build_coded_error("read-failed", Some(errno), "read() on a counter fd failed")
        }
        CounterStateError::ArithmeticFailed(failure) => {
            build_coded_error("read-failed", None, &format!("{failure:?}"))
        }
    }
}

fn convert_reading(reading: &SummedSample) -> Result<JsCounterReading> {
    let convert = |value: u64| {
        convert_to_safe_number(value).map_err(|loss| {
            build_coded_error("precision", None, &format!("{} exceeds 2^53", loss.value))
        })
    };
    Ok(JsCounterReading {
        instructions: convert(reading.instructions)?,
        time_enabled_ns: convert(reading.time_enabled)?,
        time_running_ns: convert(reading.time_running)?,
        multiplexed: reading.multiplexed,
    })
}

#[napi]
pub fn check_native_capability() -> JsCapabilityReport {
    let outcome = probe_capability();
    JsCapabilityReport {
        available: outcome.reason.is_none(),
        reason: outcome.reason.map(|r| r.describe_code().to_string()),
        errno: outcome.errno.map(|e| describe_errno(e).to_string()),
        paranoid: outcome.paranoid,
        seccomp_mode: outcome.seccomp_mode.map(u32::from),
        hybrid: outcome.hybrid,
    }
}

/// Fixed native workload for tests and calibration.
#[napi]
pub fn run_calibration_spin(iterations: f64) -> f64 {
    calibration::run_calibration_spin(iterations as u64) as f64
}
