//! The main window. It's made when it's needed and destroyed when it closes, web view and
//! all, so a Raptr that only runs servers in the background costs the engine and the tray
//! and nothing more.

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

pub const MAIN: &str = "main";

/// Opens the main window, or brings it forward if it's open.
pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    let builder = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
        .title(if cfg!(debug_assertions) {
            "Raptr Dev"
        } else {
            "Raptr"
        })
        .inner_size(1180.0, 760.0)
        .min_inner_size(900.0, 600.0)
        .visible(true);
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true);
    match builder.build() {
        Ok(window) => {
            let _ = window.set_focus();
            // Development builds wear a badge on the Dock icon.
            #[cfg(all(debug_assertions, target_os = "macos"))]
            let _ = window.set_badge_label(Some("DEV".into()));
        }
        Err(e) => tracing::error!("couldn't open the window: {e}"),
    }
}

/// The window is gone: nothing listens to events any more, and on macOS Raptr leaves the
/// Dock and stays in the menu bar.
pub fn closed(app: &AppHandle) {
    crate::engine::drop_subscriptions(&app.state::<crate::engine::Engine>());
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
}
