//! This module holds the hot path. `openNativeCounter` returns a counter as plain `start`, `read`,
//! `stop` and `close` functions that take no arguments and carry the counter as their data, so a
//! call fetches that pointer and nothing else, skipping napi-rs's per-call checks. One owner
//! object per counter frees it, and each function holds the owner in a property JavaScript can't
//! change, so the counter outlives every function. Readings land in one `Float64Array` per
//! JavaScript thread, exported as `reading`, which the wrapper reads right after each call.

use std::{
    cell::{Cell, RefCell, RefMut},
    ffi::{CStr, CString, c_void},
    mem::size_of,
    ptr,
};

use clockless_core::{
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

type CounterCallback =
    unsafe extern "C" fn(sys::napi_env, sys::napi_callback_info) -> sys::napi_value;

thread_local! {
    /// This thread's reading array, set when the module loads on it.
    static THREAD_READING: Cell<*mut ReadingSlots> = const { Cell::new(ptr::null_mut()) };
}

/// Adds this thread's `reading` array to the module's exports, kept for the module's lifetime.
#[napi(module_exports)]
pub fn install_reading_array(exports: Object, env: Env) -> napi::Result<()> {
    // SAFETY: napi-rs passes this module's live env and exports object, on the JavaScript thread.
    unsafe { install_into(env.raw(), exports.raw()) }
        .map_err(|error| napi::Error::from_reason(error.to_string()))
}

/// Opens a counter for `scope` as `{ start, read, stop, close }`.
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
    // SAFETY: napi-rs passes the calling thread's live env, and `handle.reading` belongs to it.
    Ok(unsafe { handle.bind_functions(env.raw())? })
}

/// # Counter Handle
///
/// What a counter's functions carry: the counter, until it's closed or its owner collected.
struct CounterHandle {
    counter: RefCell<Option<InstructionCounter>>,
    reading: *mut ReadingSlots,
}

impl CounterHandle {
    /// The counter's functions, and the owner object they hold that frees this handle.
    ///
    /// # Safety
    ///
    /// `env` must be the calling thread's live env, and `self.reading` null or this thread's
    /// reading array.
    unsafe fn bind_functions(
        self: Box<Self>,
        env: sys::napi_env,
    ) -> Result<RawJsValue, BindingError> {
        let data = Box::into_raw(self).cast::<c_void>();
        let mut owner = ptr::null_mut();
        // SAFETY: `env` is live, and `release_handle` frees `data` exactly once, when the owner is
        // collected or the env torn down.
        let created = unsafe {
            sys::napi_create_external(env, data, Some(release_handle), ptr::null_mut(), &mut owner)
        };
        if created != sys::Status::napi_ok {
            // SAFETY: the owner wasn't created, so `data` from `Box::into_raw` is still ours alone.
            drop(unsafe { Box::from_raw(data.cast::<Self>()) });
        }
        check_status(created)?;

        let mut functions = ptr::null_mut();
        // SAFETY: `env` is live and `functions` a writable local.
        check_status(unsafe { sys::napi_create_object(env, &mut functions) })?;
        let callbacks: [(&CStr, CounterCallback); 4] = [
            (c"start", start_callback),
            (c"read", read_callback),
            (c"stop", stop_callback),
            (c"close", close_callback),
        ];
        for (name, callback) in callbacks {
            // SAFETY: `owner` is live in `env`; the function holds it, so `data` outlives it.
            let function = unsafe { Self::create_function(env, name, callback, data, owner)? };
            // SAFETY: both values are live in `env`.
            unsafe { set_property(env, functions, name, function) }?;
        }
        Ok(RawJsValue(functions))
    }

    /// A function calling `callback` with `data`, holding `owner` in a property that can't be
    /// written, deleted or redefined, so `owner`, and the handle it frees, outlive the function.
    ///
    /// # Safety
    ///
    /// `env` must be live, `owner` an object in it, and `data` the handle `owner` frees.
    unsafe fn create_function(
        env: sys::napi_env,
        name: &CStr,
        callback: CounterCallback,
        data: *mut c_void,
        owner: sys::napi_value,
    ) -> Result<sys::napi_value, BindingError> {
        let mut function = ptr::null_mut();
        // SAFETY: `env` is live, `name` NUL-terminated, and `callback` a `napi_callback`.
        check_status(unsafe {
            sys::napi_create_function(env, name.as_ptr(), -1, Some(callback), data, &mut function)
        })?;
        let holds_owner = sys::napi_property_descriptor {
            utf8name: c"owner".as_ptr(),
            name: ptr::null_mut(),
            method: None,
            getter: None,
            setter: None,
            value: owner,
            attributes: sys::PropertyAttributes::default,
            data: ptr::null_mut(),
        };
        // SAFETY: `function` and `owner` are live in `env`, and the descriptor outlives the call.
        check_status(unsafe { sys::napi_define_properties(env, function, 1, &holds_owner) })?;
        Ok(function)
    }

    fn start(&self) -> Result<(), napi::Error<JsErrorCode>> {
        Ok(self.borrow_counter()?.start()?)
    }

    fn read(&self) -> Result<(), napi::Error<JsErrorCode>> {
        let reading = self.borrow_counter()?.read()?;
        Ok(self.write_reading(&reading)?)
    }

    fn stop(&self) -> Result<(), napi::Error<JsErrorCode>> {
        let reading = self.borrow_counter()?.stop()?;
        Ok(self.write_reading(&reading)?)
    }

    fn close(&self) -> Result<(), napi::Error<JsErrorCode>> {
        self.counter.borrow_mut().take();
        Ok(())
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
            // SAFETY: a non-null `reading` is this thread's array, an aligned 32-byte ArrayBuffer
            // kept alive by a reference for the module's lifetime; only this thread writes it.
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

/// Creates this thread's reading array, kept alive by a reference that's never released.
///
/// # Safety
///
/// `env` must be the calling thread's live env and `exports` an object in it.
unsafe fn install_into(env: sys::napi_env, exports: sys::napi_value) -> Result<(), BindingError> {
    let mut data = ptr::null_mut();
    let mut buffer = ptr::null_mut();
    let mut reading = ptr::null_mut();
    let mut buffer_ref = ptr::null_mut();
    // SAFETY: `env` is live and both out-pointers are writable locals.
    check_status(unsafe {
        sys::napi_create_arraybuffer(env, size_of::<ReadingSlots>(), &mut data, &mut buffer)
    })?;
    // SAFETY: `buffer` is a 32-byte ArrayBuffer in `env`, exactly four f64 slots from offset 0.
    check_status(unsafe {
        sys::napi_create_typedarray(
            env,
            sys::TypedarrayType::float64_array,
            4,
            buffer,
            0,
            &mut reading,
        )
    })?;
    // SAFETY: `buffer` is a live value in `env`; the reference keeps it, and so `data`, alive.
    check_status(unsafe { sys::napi_create_reference(env, buffer, 1, &mut buffer_ref) })?;
    // SAFETY: `exports` and `reading` are live values in `env`.
    unsafe { set_property(env, exports, c"reading", reading) }?;
    THREAD_READING.set(data.cast());
    Ok(())
}

/// # Safety
///
/// Only Node-API calls these, with a live env and the callback info of a function from
/// `create_function`.
unsafe extern "C" fn start_callback(
    env: sys::napi_env,
    info: sys::napi_callback_info,
) -> sys::napi_value {
    // SAFETY: as this function's own contract.
    unsafe { call_bound(env, info, CounterHandle::start) }
}

/// # Safety
///
/// As `start_callback`.
unsafe extern "C" fn read_callback(
    env: sys::napi_env,
    info: sys::napi_callback_info,
) -> sys::napi_value {
    // SAFETY: as this function's own contract.
    unsafe { call_bound(env, info, CounterHandle::read) }
}

/// # Safety
///
/// As `start_callback`.
unsafe extern "C" fn stop_callback(
    env: sys::napi_env,
    info: sys::napi_callback_info,
) -> sys::napi_value {
    // SAFETY: as this function's own contract.
    unsafe { call_bound(env, info, CounterHandle::stop) }
}

/// # Safety
///
/// As `start_callback`.
unsafe extern "C" fn close_callback(
    env: sys::napi_env,
    info: sys::napi_callback_info,
) -> sys::napi_value {
    // SAFETY: as this function's own contract.
    unsafe { call_bound(env, info, CounterHandle::close) }
}

/// Runs `call` on the calling function's counter, throwing its error; arguments are ignored.
///
/// # Safety
///
/// `env` and `info` must come from Node-API calling a function from `create_function`.
unsafe fn call_bound(
    env: sys::napi_env,
    info: sys::napi_callback_info,
    call: fn(&CounterHandle) -> Result<(), napi::Error<JsErrorCode>>,
) -> sys::napi_value {
    let mut data = ptr::null_mut();
    // SAFETY: `env` and `info` come from Node-API for this call; no arguments are fetched.
    let fetched = unsafe {
        sys::napi_get_cb_info(
            env,
            info,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut data,
        )
    };
    if fetched != sys::Status::napi_ok || data.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: `data` is the handle the function's owner frees. The function is being called, so
    // it's reachable, and so is the owner it holds: the finalizer hasn't run. Only shared borrows
    // are made.
    let handle = unsafe { &*data.cast::<CounterHandle>() };
    if let Err(error) = call(handle) {
        let code = CString::new(error.status.as_ref()).unwrap_or_default();
        let message = CString::new(error.reason).unwrap_or_default();
        // SAFETY: `env` is live and both strings are NUL-terminated for the duration of the call.
        unsafe { sys::napi_throw_error(env, code.as_ptr(), message.as_ptr()) };
    }
    ptr::null_mut()
}

/// Frees a counter's handle once its owner, and so every function holding it, is collected.
///
/// # Safety
///
/// Only Node-API calls it, once, with the `data` registered in `bind_functions`.
unsafe extern "C" fn release_handle(_env: sys::napi_env, data: *mut c_void, _hint: *mut c_void) {
    // SAFETY: `data` came from `Box::into_raw`, and Node-API finalizes it exactly once, after no
    // function holding the owner can be called.
    drop(unsafe { Box::from_raw(data.cast::<CounterHandle>()) });
}

/// # Safety
///
/// `env` must be live, and `object` and `value` values in it.
unsafe fn set_property(
    env: sys::napi_env,
    object: sys::napi_value,
    name: &CStr,
    value: sys::napi_value,
) -> Result<(), BindingError> {
    // SAFETY: guaranteed by the caller; `name` is NUL-terminated.
    check_status(unsafe { sys::napi_set_named_property(env, object, name.as_ptr(), value) })
}

fn check_status(status: sys::napi_status) -> Result<(), BindingError> {
    match status {
        sys::Status::napi_ok => Ok(()),
        status => Err(BindingError::NapiCallFailed(status)),
    }
}
