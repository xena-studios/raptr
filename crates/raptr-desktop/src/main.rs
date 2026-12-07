//! Raptr's desktop app: the Tauri shell around the engine.
//!
//! The React app (`web/apps/app`) is the UI and reaches the engine only through the
//! protocol. What this crate grows into (roadmap phase 2, decision 0007): owning a
//! `raptr_core::Core`, the `rpc` command and `subscribe` channel, the tray, and a window
//! whose web view is destroyed on close.

// No console window behind the app on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("Raptr couldn't start its window");
}
