//! This module holds the hot path. `openNativeCounter` returns a counter as one native function
//! carrying it as its data, called with an operation number: 0 start, 1 read, 2 stop, 3 close. A
//! call fetches its data and one integer and nothing else, skipping napi-rs's per-call checks.
//! Readings land in one `Float64Array` per JavaScript thread, exported as `reading`, which the
//! wrapper reads right after each call.

use std::{
    cell::{Cell, RefCell, RefMut},
    ffi::{CStr, CString, c_void},
    mem::size_of,
    ptr,
};

use instruction_counter_core::{
    CounterError, InstructionCounter, JsErrorCode, SummedSample, convert_to_safe_number,
};
use napi::{
    Env, JsValue,
    bindgen_prelude::{Object, ToNapiValue},
    sys,
};
use napi_derive::napi;

use crate::{
    binding_error::BindingError, install_log_subscriber, js_counter_scope::JsCounterScope,
};

/// The reading's slots: instructions, enabled ns, running ns, and 1 when multiplexed.
type ReadingSlots = [f64; 4];

thread_local! {
    /// This thread's reading array, set when the module loads on it.
    static THREAD_READING: Cell<*mut ReadingSlots> = const { Cell::new(ptr::null_mut()) };
}

/// Adds this thread's `reading` array to the module's exports, kept for the module's lifetime.
#[napi(module_exports)]
pub fn install_reading_array(exports: Object, env: Env) -> napi::Result<()> {
    unsafe { install_into(env.raw(), exports.raw()) }
        .map_err(|error| napi::Error::from_reason(error.to_string()))
}

/// Opens a counter for `scope` as a function taking an operation number.
#[napi]
pub fn open_native_counter(
    env: Env,
    scope: JsCounterScope,
) -> napi::Result<RawJsValue, JsErrorCode> {
    install_log_subscriber();
    let handle = Box::new(CounterHandle {
        counter: RefCell::new(Some(InstructionCounter::new(scope.parse_target()?)?)),
        reading: THREAD_READING.get(),
    });
    Ok(unsafe { handle.create_function(env.raw())? })
}

/// # Counter Handle
///
/// The data of a counter's function: the counter, until it's closed or the function collected.
struct CounterHandle {
    counter: RefCell<Option<InstructionCounter>>,
    reading: *mut ReadingSlots,
}

impl CounterHandle {
    unsafe fn create_function(
        self: Box<Self>,
        env: sys::napi_env,
    ) -> Result<RawJsValue, BindingError> {
        let data = Box::into_raw(self).cast::<c_void>();
        let mut function = ptr::null_mut();
        let status = unsafe {
            let created = sys::napi_create_function(
                env,
                c"counter".as_ptr(),
                -1,
                Some(counter_callback),
                data,
                &mut function,
            );
            if created == sys::Status::napi_ok {
                sys::napi_add_finalizer(
                    env,
                    function,
                    data,
                    Some(release_handle),
                    ptr::null_mut(),
                    ptr::null_mut(),
                )
            } else {
                created
            }
        };
        if status != sys::Status::napi_ok {
            unsafe { drop(Box::from_raw(data.cast::<Self>())) };
        }
        check_status(status)?;
        Ok(RawJsValue(function))
    }

    /// Runs `operation`, which must be exactly 0, 1, 2 or 3; anything else, even 1.5 or NaN, is refused.
    fn run(&self, operation: f64) -> Result<(), napi::Error<JsErrorCode>> {
        let known = (operation.fract() == 0.0 && (0.0..=3.0).contains(&operation))
            .then_some(operation as u8);
        match known {
            Some(0) => Ok(self.borrow_counter()?.start()?),
            Some(1) => {
                let reading = self.borrow_counter()?.read()?;
                Ok(self.write_reading(&reading)?)
            }
            Some(2) => {
                let reading = self.borrow_counter()?.stop()?;
                Ok(self.write_reading(&reading)?)
            }
            Some(3) => {
                self.counter.borrow_mut().take();
                Ok(())
            }
            _ => Err(BindingError::UnknownOperation(operation).into()),
        }
    }

    /// The open counter. No call reaches back into JavaScript, so the borrow can't be re-entered.
    fn borrow_counter(&self) -> Result<RefMut<'_, InstructionCounter>, BindingError> {
        RefMut::filter_map(self.counter.borrow_mut(), Option::as_mut)
            .map_err(|_| BindingError::CounterClosed)
    }

    fn write_reading(&self, reading: &SummedSample) -> Result<(), CounterError> {
        let values = [
            convert_to_safe_number(reading.instructions)?,
            convert_to_safe_number(reading.time_enabled.as_nanos())?,
            convert_to_safe_number(reading.time_running.as_nanos())?,
            f64::from(u8::from(reading.multiplexed)),
        ];
        if !self.reading.is_null() {
            unsafe { self.reading.write(values) };
        }
        Ok(())
    }
}

/// # Raw JS Value
///
/// A JavaScript value built with raw Node-API calls, returned through napi-rs untouched.
pub struct RawJsValue(sys::napi_value);

impl ToNapiValue for RawJsValue {
    unsafe fn to_napi_value(_env: sys::napi_env, value: Self) -> napi::Result<sys::napi_value> {
        Ok(value.0)
    }
}

unsafe fn install_into(env: sys::napi_env, exports: sys::napi_value) -> Result<(), BindingError> {
    let mut data = ptr::null_mut();
    let mut buffer = ptr::null_mut();
    let mut reading = ptr::null_mut();
    let mut buffer_ref = ptr::null_mut();
    unsafe {
        check_status(sys::napi_create_arraybuffer(
            env,
            size_of::<ReadingSlots>(),
            &mut data,
            &mut buffer,
        ))?;
        check_status(sys::napi_create_typedarray(
            env,
            sys::TypedarrayType::float64_array,
            4,
            buffer,
            0,
            &mut reading,
        ))?;
        check_status(sys::napi_create_reference(env, buffer, 1, &mut buffer_ref))?;
        set_property(env, exports, c"reading", reading)?;
    }
    THREAD_READING.set(data.cast());
    Ok(())
}

/// Runs the operation passed as the only argument on the function's counter, throwing its error.
unsafe extern "C" fn counter_callback(
    env: sys::napi_env,
    info: sys::napi_callback_info,
) -> sys::napi_value {
    let mut argc = 1;
    let mut argv = [ptr::null_mut(); 1];
    let mut data = ptr::null_mut();
    let mut operation = f64::NAN;
    unsafe {
        let fetched = sys::napi_get_cb_info(
            env,
            info,
            &mut argc,
            argv.as_mut_ptr(),
            ptr::null_mut(),
            &mut data,
        );
        if fetched != sys::Status::napi_ok || data.is_null() {
            return ptr::null_mut();
        }
        // A non-number leaves it NaN, which `run` refuses.
        sys::napi_get_value_double(env, argv[0], &mut operation);
    }
    let handle = unsafe { &*data.cast::<CounterHandle>() };
    if let Err(error) = handle.run(operation) {
        let code = CString::new(error.status.as_ref()).unwrap_or_default();
        let message = CString::new(error.reason).unwrap_or_default();
        unsafe { sys::napi_throw_error(env, code.as_ptr(), message.as_ptr()) };
    }
    ptr::null_mut()
}

unsafe extern "C" fn release_handle(_env: sys::napi_env, data: *mut c_void, _hint: *mut c_void) {
    unsafe { drop(Box::from_raw(data.cast::<CounterHandle>())) };
}

unsafe fn set_property(
    env: sys::napi_env,
    object: sys::napi_value,
    name: &CStr,
    value: sys::napi_value,
) -> Result<(), BindingError> {
    check_status(unsafe { sys::napi_set_named_property(env, object, name.as_ptr(), value) })
}

fn check_status(status: sys::napi_status) -> Result<(), BindingError> {
    match status {
        sys::Status::napi_ok => Ok(()),
        status => Err(BindingError::NapiCallFailed(status)),
    }
}
