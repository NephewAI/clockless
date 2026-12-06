//! This module holds `NativeInstructionCounter`, the counter class JavaScript holds, and
//! `JsCounterReading`, a reading as JavaScript numbers.

use instruction_counter_core::{InstructionCounter, SummedSample, convert_to_safe_number};
use napi::bindgen_prelude::*;
use napi_derive::napi;

use crate::{
    coded_error::{build_coded_error, convert_counter_error, convert_open_error},
    install_log_subscriber,
    js_counter_scope::JsCounterScope,
};

/// # Native Instruction Counter
///
/// An `InstructionCounter` for JavaScript. GC timing can't be relied on to close fds, so
/// `closeCounter` drops the counter early.
#[napi]
pub struct NativeInstructionCounter {
    counter: Option<InstructionCounter>,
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
