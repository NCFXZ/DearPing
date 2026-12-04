mod platform;

use dearping_core::platform::PlatformAdapter;
use std::sync::Arc;

#[cfg(debug_assertions)]
fn diagnostic_directory(variable: &str, name: &str, adapter: &platform::MacosPlatformAdapter) -> Option<std::ffi::CString> {
    let directory = std::env::var_os(variable)?;
    assert!(!adapter.uses_default_profile(), "{name} must not use the normal Application Support profile");
    assert!(std::path::Path::new(&directory).is_absolute(), "{name} output directory must be absolute");
    let directory = directory.to_str().unwrap_or_else(|| panic!("{name} output directory must be UTF-8"));
    Some(std::ffi::CString::new(directory).expect("Diagnostic output directory contains NUL"))
}

fn main() {
    let adapter = Arc::new(platform::MacosPlatformAdapter::new());
    #[cfg(debug_assertions)]
    let trace_dir = diagnostic_directory("DEARPING_DESKTOP_TRACE_DIR", "Desktop trace", &adapter);
    #[cfg(debug_assertions)]
    let smoke_dir = diagnostic_directory("DEARPING_NATIVE_SMOKE_DIR", "Native smoke", &adapter);
    let _instance = match platform::acquire_profile_instance(&adapter.app_data_dir()) {
        Ok(lock) => lock,
        Err(platform::ProfileLockError::AlreadyRunning) => {
            eprintln!("DearPing: profile is already in use");
            return;
        }
        Err(error) => {
            eprintln!("DearPing: {error}");
            std::process::exit(1);
        }
    };
    #[cfg(debug_assertions)]
    if trace_dir.is_some() || smoke_dir.is_some() || std::env::var_os("DEARPING_TEST_CAMERA").is_some() {
        // The lock has created any missing directories. Compare the actual
        // filesystem identities before enabling diagnostics on this profile.
        assert!(!adapter.uses_default_profile(), "Diagnostics require an isolated test profile");
    }
    #[cfg(debug_assertions)]
    if let Some(directory) = trace_dir {
        extern "C" { fn dp_start_desktop_trace(path: *const std::ffi::c_char); }
        unsafe { dp_start_desktop_trace(directory.as_ptr()); }
    }
    #[cfg(debug_assertions)]
    if let Some(directory) = smoke_dir {
        extern "C" { fn dp_start_development_smoke(path: *const std::ffi::c_char); }
        unsafe { dp_start_development_smoke(directory.as_ptr()); }
    }
    dearping_tauri_core::run(tauri::generate_context!(), adapter);
}
