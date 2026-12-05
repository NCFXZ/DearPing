#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod platform_windows;
mod popup_native;
mod quick_send_hotkey;
mod tray_artwork;

use std::sync::Arc;
use dearping_core::platform::PlatformAdapter;

fn main() {
    let adapter = Arc::new(platform_windows::WindowsPlatformAdapter::new());
    let Some(_instance) = platform_windows::acquire_profile_instance(&adapter.app_data_dir()) else { return; };
    dearping_tauri_core::run(tauri::generate_context!(), adapter);
}
