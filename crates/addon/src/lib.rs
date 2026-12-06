//! Node-API bindings for `instruction-counter-core`. `index.js` wraps these into the public
//! JavaScript API and turns coded errors into its error classes.

use std::sync::Once;

use instruction_counter_core::{
    CapabilityReport, CounterError, CounterTarget, InheritMode, InstructionCounter, SummedSample,
    TaskId, calibration, capability::ProbeContext, error::describe_errno,
    sample::convert_to_safe_number,
};
use napi::bindgen_prelude::*;
use napi_derive::napi;
use tracing_subscriber::EnvFilter;

/// Errors cross into JavaScript as `instruction-counter:<code>:<errno>:<detail>`.
const ERROR_PREFIX: &str = "instruction-counter";

/// Logging stays off unless this names a tracing filter, e.g. `instruction_counter_core=debug`.
const LOG_FILTER_VARIABLE: &str = "INSTRUCTION_COUNTER_LOG";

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
    fn parse_target(&self) -> Result<CounterTarget> {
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

/// # JS Counter Reading
///
/// A reading as JavaScript numbers.
#[napi(object)]
pub struct JsCounterReading {
    /// Instructions since `start`.
    pub instructions: f64,
    /// Nanoseconds the counted threads were enabled.
    pub time_enabled_ns: f64,
    /// Nanoseconds they had a hardware counter.
    pub time_running_ns: f64,
    /// Whether the count is incomplete.
    pub multiplexed: bool,
}

impl JsCounterReading {
    fn convert(reading: &SummedSample) -> Result<Self> {
        let convert = |value| convert_to_safe_number(value).map_err(convert_counter_error);
        Ok(Self {
            instructions: convert(reading.instructions)?,
            time_enabled_ns: convert(reading.time_enabled)?,
            time_running_ns: convert(reading.time_running)?,
            multiplexed: reading.multiplexed,
        })
    }
}

/// # JS Capability Report
///
/// `CapabilityReport` for JavaScript.
#[napi(object)]
pub struct JsCapabilityReport {
    /// Whether counting works.
    pub available: bool,
    /// Why not, as a reason code.
    pub reason: Option<String>,
    /// The errno opening failed with, e.g. `EACCES`.
    pub errno: Option<String>,
    /// `kernel.perf_event_paranoid`.
    pub paranoid: Option<i32>,
    /// This process's seccomp mode.
    pub seccomp_mode: Option<u32>,
    /// Whether the CPU has more than one core PMU.
    pub hybrid: bool,
}

impl From<CapabilityReport> for JsCapabilityReport {
    fn from(report: CapabilityReport) -> Self {
        Self {
            available: report.is_available(),
            reason: report
                .reason
                .map(|reason| reason.describe_code().to_string()),
            errno: report.errno.map(|errno| describe_errno(errno).to_string()),
            paranoid: report.paranoid,
            seccomp_mode: report.seccomp_mode.map(u32::from),
            hybrid: report.hybrid,
        }
    }
}

/// # Native Instruction Counter
///
/// An `InstructionCounter` for JavaScript. GC timing can't be relied on to close fds, so
/// `closeCounter` drops the counter early.
#[napi]
pub struct NativeInstructionCounter {
    counter: Option<InstructionCounter>,
}

#[napi]
impl NativeInstructionCounter {
    /// Takes the baseline.
    #[napi]
    pub fn start_counting(&mut self) -> Result<()> {
        self.borrow_counter()?
            .start()
            .map_err(convert_counter_error)
    }

    /// The reading since `start`.
    #[napi]
    pub fn read_delta(&mut self) -> Result<JsCounterReading> {
        let reading = self
            .borrow_counter()?
            .read()
            .map_err(convert_counter_error)?;
        JsCounterReading::convert(&reading)
    }

    /// Freezes and returns the reading since `start`.
    #[napi]
    pub fn stop_counting(&mut self) -> Result<JsCounterReading> {
        let reading = self
            .borrow_counter()?
            .stop()
            .map_err(convert_counter_error)?;
        JsCounterReading::convert(&reading)
    }

    /// Closes the counter's fds.
    #[napi]
    pub fn close_counter(&mut self) {
        self.counter = None;
    }

    fn borrow_counter(&mut self) -> Result<&mut InstructionCounter> {
        self.counter
            .as_mut()
            .ok_or_else(|| build_coded_error("closed", None, "the counter is closed"))
    }
}

/// Opens a counter for `scope`.
#[napi]
pub fn open_native_counter(scope: JsCounterScope) -> Result<NativeInstructionCounter> {
    install_log_subscriber();
    let target = scope.parse_target()?;
    let counter =
        InstructionCounter::new(target).map_err(|error| convert_open_error(&error, target))?;

    Ok(NativeInstructionCounter {
        counter: Some(counter),
    })
}

/// Probes whether this thread can count.
#[napi]
pub fn check_native_capability() -> JsCapabilityReport {
    install_log_subscriber();
    CapabilityReport::probe().into()
}

/// Runs the fixed native workload the tests count.
#[napi]
pub fn run_calibration_spin(iterations: f64) -> f64 {
    calibration::run_calibration_spin(iterations as u64) as f64
}

fn install_log_subscriber() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        if let Ok(filter) = EnvFilter::try_from_env(LOG_FILTER_VARIABLE) {
            let _ = tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_writer(std::io::stderr)
                .try_init();
        }
    });
}

fn build_coded_error(code: &str, errno: Option<i32>, detail: &str) -> Error {
    let errno = errno.map_or("", describe_errno);
    Error::from_reason(format!("{ERROR_PREFIX}:{code}:{errno}:{detail}"))
}

fn convert_open_error(error: &CounterError, target: CounterTarget) -> Error {
    let reason = error.classify(target);
    let detail = match ProbeContext::read_system().paranoid {
        Some(level) => format!("{} (perf_event_paranoid={level})", error.describe_chain()),
        None => error.describe_chain(),
    };
    build_coded_error(reason.describe_code(), error.read_errno(), &detail)
}

fn convert_counter_error(error: CounterError) -> Error {
    let code = match error {
        CounterError::NotStarted => "not-started",
        CounterError::WrongThread { .. } => "wrong-thread",
        CounterError::PrecisionLoss(_) => "precision",
        _ => "read-failed",
    };
    build_coded_error(code, error.read_errno(), &error.describe_chain())
}
