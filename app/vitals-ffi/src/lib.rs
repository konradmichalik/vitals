//! C-compatible FFI surface exposing `vitals-core` to the SwiftUI
//! menubar app. The app links the core directly rather than shelling out
//! to the `vitals` binary, avoiding double parsing and binary path
//! resolution.
//!
//! Actions stay CLI-side: this crate only reads, plus the session markers
//! in the history file. The app invokes the installed `vitals` binary via
//! `Process` for `--fix`.
//!
//! Every function that returns a string returns JSON, and on failure an
//! `{"schemaVersion":...,"error":...}` object, so the Swift side never
//! has to special-case a null return.

use std::ffi::CString;
use std::os::raw::c_char;

use vitals_core::report::Mode;
use vitals_core::types::PressureLevel;

/// Collects a report with the same shape as `vitals --json` and appends
/// the sample to the history file. `detailed` adds `docker stats`, `ddev
/// list` and `tmutil` (seconds of work, meant for when the dropdown is
/// open); without it only memory and processes are read.
///
/// # Safety
/// The caller must free the returned pointer with `vitals_free_string`.
#[no_mangle]
pub extern "C" fn vitals_collect(detailed: bool) -> *mut c_char {
    into_c_string(collect_json(detailed))
}

/// The macOS memory pressure level alone, cheap enough to poll every
/// couple of seconds: 0 normal, 1 warn, 2 critical, -1 if unreadable.
#[no_mangle]
pub extern "C" fn vitals_pressure_level() -> i32 {
    match vitals_core::report::pressure_level() {
        Ok(PressureLevel::Normal) => 0,
        Ok(PressureLevel::Warn) => 1,
        Ok(PressureLevel::Critical) => 2,
        Err(_) => -1,
    }
}

/// Opens the app's session in the history file. Returns the post-mortem
/// of the previous session as JSON if it ended without a clean exit, or
/// `null`.
///
/// # Safety
/// The caller must free the returned pointer with `vitals_free_string`.
#[no_mangle]
pub extern "C" fn vitals_session_open() -> *mut c_char {
    let json = match vitals_core::history::default_path()
        .and_then(|path| vitals_core::history::open_session(&path))
    {
        Ok(incident) => to_json(&incident),
        Err(err) => error_json(&err.to_string()),
    };
    into_c_string(json)
}

/// Marks the session as ended on purpose. Call when the app quits.
#[no_mangle]
pub extern "C" fn vitals_session_close() {
    if let Ok(path) = vitals_core::history::default_path() {
        let _ = vitals_core::history::close_session(&path);
    }
}

/// The most recent detected incident as JSON, or `null`.
///
/// # Safety
/// The caller must free the returned pointer with `vitals_free_string`.
#[no_mangle]
pub extern "C" fn vitals_last_incident() -> *mut c_char {
    let incident = vitals_core::history::default_path()
        .ok()
        .and_then(|path| vitals_core::history::last_incident(&path));
    into_c_string(to_json(&incident))
}

/// Free a string previously returned by this library.
///
/// # Safety
/// `ptr` must be a pointer previously returned by this library, or null.
#[no_mangle]
pub unsafe extern "C" fn vitals_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            drop(CString::from_raw(ptr));
        }
    }
}

fn into_c_string(json: String) -> *mut c_char {
    match CString::new(json) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

fn collect_json(detailed: bool) -> String {
    let config = match vitals_core::config::load() {
        Ok(config) => config,
        Err(err) => return error_json(&err.to_string()),
    };
    let mode = if detailed {
        Mode::Detailed
    } else {
        Mode::Light
    };
    let history_path = vitals_core::history::default_path().ok();

    match vitals_core::report::collect(&config, mode, history_path.as_deref()) {
        Ok(report) => to_json(&report),
        Err(err) => error_json(&err.to_string()),
    }
}

fn to_json<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|err| error_json(&err.to_string()))
}

fn error_json(message: &str) -> String {
    serde_json::json!({
        "schemaVersion": vitals_core::types::SCHEMA_VERSION,
        "error": message,
    })
    .to_string()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn error_json_includes_schema_version_and_message() {
        let json = error_json("something went wrong");
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["schemaVersion"], vitals_core::types::SCHEMA_VERSION);
        assert_eq!(value["error"], "something went wrong");
    }

    #[test]
    fn no_incident_serializes_as_null() {
        assert_eq!(to_json(&None::<vitals_core::types::PostMortem>), "null");
    }

    #[test]
    fn vitals_free_string_is_a_no_op_on_null() {
        unsafe {
            vitals_free_string(std::ptr::null_mut());
        }
    }
}
