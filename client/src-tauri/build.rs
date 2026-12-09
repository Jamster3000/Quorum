//! Tauri build script for the desktop client.
//!
//! Delegates to `tauri_build`, which generates the build-time artifacts
//! (asset embedding, capabilities, platform glue) that the Tauri runtime
//! expects at compile time.

/// Runs the Tauri build pipeline.
fn main() {
    tauri_build::build()
}
