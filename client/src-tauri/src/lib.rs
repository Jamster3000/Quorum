//! Desktop client library entry point.
//!
//! Registers the Tauri plugins (single instance, opener, store) and the
//! IPC command handlers the frontend invokes, then hands off to the Tauri
//! runtime.

mod commands;
pub mod common;
pub mod config;

use tauri_plugin_store::Builder as StoreBuilder;

/// Builds the Tauri application and runs its event loop.
///
/// Wires up the single-instance, opener, and store plugins, registers the
/// auth and device-performance commands, and blocks until the application
/// window is closed.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            #[cfg(desktop)]
            app.handle()
                .plugin(tauri_plugin_single_instance::init(|_app, _args, _cwd| {}))?;

            Ok(())
        })
        .plugin(tauri_plugin_opener::init())
        .plugin(StoreBuilder::default().build())
        .invoke_handler(tauri::generate_handler![
            commands::auth::signup,
            commands::auth::login,
            commands::auth::refresh_token,
            commands::device_performance::get_performance_tier,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
