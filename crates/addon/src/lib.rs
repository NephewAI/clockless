//! Node-API bindings for `instruction-counter-core`. `index.js` wraps these into the public
//! JavaScript API. Errors reach JavaScript with `code` set, e.g. `EPERM` or `not-started`.
//!
//! - `native_instruction_counter`: the counter class JavaScript holds, and its readings.
//! - `js_counter_scope`: what JavaScript asks to count.
//! - `binding_error`: failures in the bindings themselves.

pub mod binding_error;
pub mod js_counter_scope;
pub mod native_instruction_counter;

use std::sync::Once;

use tracing_subscriber::EnvFilter;

/// Logging stays off unless this names a tracing filter, e.g. `instruction_counter_core=debug`.
const LOG_FILTER_VARIABLE: &str = "INSTRUCTION_COUNTER_LOG";

/// Installs a stderr log subscriber once, if `INSTRUCTION_COUNTER_LOG` is set.
pub fn install_log_subscriber() {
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
