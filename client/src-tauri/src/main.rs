//! Desktop client binary entry point.

// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// Desktop client binary entry point; delegates to the `quorum_lib` runtime.
fn main() {
    quorum_lib::run()
}
