//! This module holds `NativeInstructionCounter`, the counter class JavaScript holds, and
//! `JsCounterReading`, a reading as JavaScript numbers.

use instruction_counter_core::{
    InstructionCounter, JsErrorCode, SummedSample, convert_to_safe_number,
};
use napi_derive::napi;

use crate::{
    binding_error::BindingError, install_log_subscriber, js_counter_scope::JsCounterScope,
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
pub fn open_native_counter(
    scope: JsCounterScope,
) -> napi::Result<NativeInstructionCounter, JsErrorCode> {
    install_log_subscriber();
    let target = scope.parse_target()?;
    let counter = InstructionCounter::new(target)?;

    Ok(NativeInstructionCounter {
        counter: Some(counter),
    })
}

#[napi]
impl NativeInstructionCounter {
    /// Takes the baseline.
    #[napi]
    pub fn start_counting(&mut self) -> napi::Result<(), JsErrorCode> {
        Ok(self.borrow_counter()?.start()?)
    }

    /// The reading since `start`.
    #[napi]
    pub fn read_delta(&mut self) -> napi::Result<JsCounterReading, JsErrorCode> {
        let reading = self.borrow_counter()?.read()?;
        JsCounterReading::convert(&reading)
    }

    /// Freezes and returns the reading since `start`.
    #[napi]
    pub fn stop_counting(&mut self) -> napi::Result<JsCounterReading, JsErrorCode> {
        let reading = self.borrow_counter()?.stop()?;
        JsCounterReading::convert(&reading)
    }

    /// Closes the counter's fds.
    #[napi]
    pub fn close_counter(&mut self) {
        self.counter = None;
    }

    fn borrow_counter(&mut self) -> napi::Result<&mut InstructionCounter, JsErrorCode> {
        Ok(self.counter.as_mut().ok_or(BindingError::CounterClosed)?)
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
    fn convert(reading: &SummedSample) -> napi::Result<Self, JsErrorCode> {
        let convert =
            |value: u128| -> napi::Result<f64, JsErrorCode> { Ok(convert_to_safe_number(value)?) };
        Ok(Self {
            instructions: convert(reading.instructions.into())?,
            time_enabled_ns: convert(reading.time_enabled.as_nanos())?,
            time_running_ns: convert(reading.time_running.as_nanos())?,
            multiplexed: reading.multiplexed,
        })
    }
}
